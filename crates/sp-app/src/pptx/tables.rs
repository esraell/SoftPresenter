//! Tables. A slide here has no table of its own, so one comes in as what a slide does have: each
//! cell's words in a box in the cell's place, with the cell's fill, and the borders as lines on top,
//! one for each run of borders that look alike.
//!
//! What a cell and its borders look like is said by the cell itself, or else by the table's style: one
//! the file holds, or one PowerPoint has built in ([`table_styles`]). A style has parts (the whole
//! table, every other row, the first row and so on), the more special going before the more general;
//! a part's left, right, top and bottom lines are those around all of its cells, and `insideH` and
//! `insideV` those between them.
//!
//! A row is at least as high as the file says, and higher when its words need it. PowerPoint keeps the
//! height it came to only for the table as a whole (its frame), so which rows grew is found by
//! measuring their words.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::ops::Range;

use super::*;

/// The most cells of a table that is read. (PowerPoint makes none of more than 75 by 75.)
const MOST_CELLS: usize = 10_000;
/// What measuring a box counts for, besides the bytes of its words.
const BOX: usize = 32;
/// Words that would fit their cell at this share of their size are drawn a little smaller, as the
/// typeface found here may be wider than the one the table was made with. Words that need more room
/// than that make their row higher.
const A_LITTLE_SMALLER: f32 = 0.8;
/// A line a little too long for its box is on one row at this share of its size, or more. One that would
/// need less than the second share is broken when it is drawn, whatever its box says.
const NEARLY_ONE_ROW: f32 = 0.92;
const NEVER_ONE_ROW: f32 = 0.68;
/// Words that come in smaller than this share of their size are named. A word wider than its column
/// is made as much smaller as it takes: PowerPoint breaks it anywhere, which can't be done here. So are
/// words written up or down a cell's side, which don't make its row higher here.
const MUCH_SMALLER: f32 = 0.5;
/// No words are made smaller than this share of their size.
const SMALLEST: f32 = 0.05;
/// Higher than any cell: for words of which only the width matters.
const VERY_HIGH: f32 = 1e6;
/// The width of a line that doesn't say its own, in EMU.
const ONE_POINT: f64 = EMU_PER_POINT;

/// The parts of a table's style, the weakest first.
const PARTS: [&str; 13] = [
    "wholeTbl", "band1H", "band2H", "band1V", "band2V", "lastCol", "firstCol", "lastRow", "seCell", "swCell",
    "firstRow", "neCell", "nwCell",
];

/// The lines of a part, by [`Side`] and then the two inside it.
const LINES: [&str; 6] = ["left", "right", "top", "bottom", "insideV", "insideH"];
/// The lines of a cell, by [`Side`] and then the two across it.
const CELL_LINES: [&str; 6] = ["lnL", "lnR", "lnT", "lnB", "lnTlToBr", "lnBlToTr"];

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// A line as far as something says what it is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Line {
    /// In EMU.
    width: Option<f64>,
    /// Its colour, or that it isn't drawn.
    colour: Option<Option<Rgba>>,
}

/// A line that is drawn: its width in EMU, and its colour.
type Drawn = (f64, Rgba);

/// Such a line with where it starts and ends.
type Placed = ((f32, f32), (f32, f32), Drawn);

impl Line {
    fn read(ln: Node, colours: &Colours) -> Line {
        let colour = read_fill(ln, colours).map(|fill| match fill {
            Fill::Solid(colour) | Fill::Gradient(colour, _) => Some(colour),
            Fill::None | Fill::Picture(..) => None,
        });
        Line { width: amount(ln, "w"), colour }
    }

    fn said(&self) -> bool {
        *self != Line::default()
    }

    /// This line, with what it leaves unsaid taken from a weaker one.
    fn over(self, weaker: Line) -> Line {
        Line { width: self.width.or(weaker.width), colour: self.colour.or(weaker.colour) }
    }

    fn drawn(self) -> Option<Drawn> {
        let colour = self.colour.flatten().filter(|colour| colour.a > 0)?;
        Some((self.width.unwrap_or(ONE_POINT), colour))
    }
}

/// A length in EMU that can be added up: not below nothing, and no longer than any slide is.
pub(super) fn amount(node: Node, name: &str) -> Option<f64> {
    num(node, name).map(|length| length.clamp(0.0, 1e8))
}

/// One part of a table's style.
#[derive(Default)]
struct Part {
    fill: Option<Fill>,
    words: Level,
    lines: [Line; 6],
}

/// A table's style, in the colours of the slide it is on. (A picture among its fills is named by its
/// path: its id would be one of the links of the part the style is in.)
pub(super) struct TableStyle {
    background: Option<Fill>,
    parts: Vec<Part>,
}

/// The table styles a deck holds, by their ids in capitals.
#[derive(Default)]
pub(super) struct Styles<'p> {
    document: Option<Doc<'p>>,
    by_id: HashMap<String, NodeId>,
    rels: Rels,
}

/// The styles the tables of one slide have, each read once.
pub(super) type Looks = HashMap<Which, Rc<TableStyle>>;

/// Where a table's style is.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Which {
    InTheFile(NodeId),
    BuiltIn(&'static str),
}

/// What reading the tables of a deck keeps from one to the next.
#[derive(Default)]
pub(super) struct Kept<'p> {
    styles: OnceCell<Styles<'p>>,
    measure: RefCell<Option<Measure>>,
}

struct Measure {
    fonts: sp_render::Fonts,
    theme: sp_model::Theme,
}

/// Where a part of the style applies.
struct Area {
    /// Its place in [`PARTS`].
    part: usize,
    rows: Range<usize>,
    cols: Range<usize>,
}

/// A cell, over all the rows and columns it takes.
struct TableCell<'a, 'b> {
    node: Node<'a, 'b>,
    rows: Range<usize>,
    cols: Range<usize>,
    /// The parts of the style it is in, the strongest first.
    areas: Vec<Area>,
}

/// A table's cells in their places.
struct Grid<'a, 'b> {
    rows: usize,
    cols: usize,
    cells: Vec<TableCell<'a, 'b>>,
    /// Which cell each place belongs to, row by row.
    of: Vec<Option<usize>>,
    /// What each place's own properties say of its lines: also one that is part of a cell beside it.
    lines: Vec<[Line; 6]>,
}

/// The table of a frame that holds one.
pub(super) fn table_in<'a, 'b>(frame: Node<'a, 'b>) -> Option<Node<'a, 'b>> {
    child(child(child(frame, "graphic")?, "graphicData")?, "tbl")
}

/// Which special rows and columns a table's style is asked for.
struct Asked {
    first_row: bool,
    last_row: bool,
    first_col: bool,
    last_col: bool,
    band_row: bool,
    band_col: bool,
}

impl Asked {
    fn read(properties: Option<Node>) -> Asked {
        let has = |name| properties.and_then(|p| flag(p, name)) == Some(true);
        Asked {
            first_row: has("firstRow"),
            last_row: has("lastRow"),
            first_col: has("firstCol"),
            last_col: has("lastCol"),
            band_row: has("bandRow"),
            band_col: has("bandCol"),
        }
    }

    /// The parts of the style a cell at a place is in, the strongest first.
    fn areas(&self, (row, col): (usize, usize), (rows, cols): (usize, usize)) -> Vec<Area> {
        let (top, bottom) = (self.first_row && row == 0, self.last_row && row + 1 == rows);
        let (left, right) = (self.first_col && col == 0, self.last_col && col + 1 == cols);
        // The rows and columns between the special ones.
        let within = |first: bool, last: bool, all: usize| usize::from(first)..all.saturating_sub(usize::from(last));
        let (body_rows, body_cols) =
            (within(self.first_row, self.last_row, rows), within(self.first_col, self.last_col, cols));
        let one = |at: usize| at..at + 1;
        let mut areas = Vec::new();
        let mut add = |name: &str, rows: Range<usize>, cols: Range<usize>| {
            areas.extend(PARTS.iter().position(|part| *part == name).map(|part| Area { part, rows, cols }));
        };
        add("wholeTbl", 0..rows, 0..cols);
        if self.band_row && body_rows.contains(&row) {
            let name = if (row - body_rows.start) % 2 == 0 { "band1H" } else { "band2H" };
            add(name, one(row), 0..cols);
        }
        if self.band_col && body_rows.contains(&row) && body_cols.contains(&col) {
            let name = if (col - body_cols.start) % 2 == 0 { "band1V" } else { "band2V" };
            add(name, body_rows, one(col));
        }
        for (there, name) in [(right, "lastCol"), (left, "firstCol")] {
            if there {
                add(name, 0..rows, one(col));
            }
        }
        for (there, name) in [(bottom, "lastRow"), (top, "firstRow")] {
            if there {
                add(name, one(row), 0..cols);
            }
        }
        for (there, name) in
            [(bottom && right, "seCell"), (bottom && left, "swCell"), (top && right, "neCell"), (top && left, "nwCell")]
        {
            if there {
                add(name, one(row), one(col));
            }
        }
        areas.sort_by_key(|area| std::cmp::Reverse(area.part));
        areas
    }
}

impl<'a, 'b> Grid<'a, 'b> {
    /// The cells of a table that isn't too large, and those that are hidden under another.
    fn read(table: Node<'a, 'b>, cols: usize, rows: usize, colours: &Colours) -> (Grid<'a, 'b>, Vec<Node<'a, 'b>>) {
        let asked = Asked::read(child(table, "tblPr"));
        let places = rows * cols;
        let mut grid =
            Grid { rows, cols, cells: Vec::new(), of: vec![None; places], lines: vec![Default::default(); places] };
        let mut under = Vec::new();
        for (row, line) in children(table, "tr").enumerate() {
            let mut col = 0;
            for node in children(line, "tc") {
                let merged = ["hMerge", "vMerge"].iter().any(|name| flag(node, name) == Some(true));
                // One that isn't said to be part of another goes in the next place that is free.
                while !merged && col < cols && grid.of[row * cols + col].is_some() {
                    col += 1;
                }
                if col >= cols {
                    break;
                }
                let at = row * cols + col;
                if let Some(properties) = child(node, "tcPr") {
                    for ln in properties.children().filter(Node::is_element) {
                        if let Some(which) = CELL_LINES.iter().position(|name| is(ln, name)) {
                            grid.lines[at][which] = Line::read(ln, colours);
                        }
                    }
                }
                if grid.of[at].is_some() {
                    under.push(node);
                } else {
                    let span = |name| num(node, name).unwrap_or(1.0).clamp(1.0, MOST_CELLS as f64).max(1.0) as usize;
                    let (rows, cols) = grid.take((row, col), (span("rowSpan"), span("gridSpan")));
                    let areas = asked.areas((row, col), (grid.rows, grid.cols));
                    grid.cells.push(TableCell { node, rows, cols, areas });
                }
                col += 1;
            }
        }
        (grid, under)
    }

    /// Gives the next cell the places it asks for, as far as they are there and free. (Each place looked
    /// at is taken, but for one row's at most, which is no longer than what was: the work is no more
    /// than the places there are, whatever the cells ask for.)
    fn take(&mut self, (row, col): (usize, usize), (high, wide): (usize, usize)) -> (Range<usize>, Range<usize>) {
        let free = |of: &[Option<usize>], row: usize, col: usize| of[row * self.cols + col].is_none();
        let last_col = self.cols.min(col.saturating_add(wide));
        let last_row = self.rows.min(row.saturating_add(high));
        let to_col = (col + 1..last_col).find(|at| !free(&self.of, row, *at)).unwrap_or(last_col);
        let whole = |of: &[Option<usize>], row: usize| (col..to_col).all(|at| free(of, row, at));
        let to_row = (row + 1..last_row).find(|at| !whole(&self.of, *at)).unwrap_or(last_row);
        for at in row..to_row {
            self.of[at * self.cols + col..at * self.cols + to_col].fill(Some(self.cells.len()));
        }
        (row..to_row, col..to_col)
    }

    /// What one side of a place says of its line, and how strongly.
    fn side(&self, style: &TableStyle, (row, col): (usize, usize), side: Side) -> Option<(usize, Line)> {
        let at = row * self.cols + col;
        let cell = &self.cells[self.of[at]?];
        let first = cell.rows.start * self.cols + cell.cols.start;
        let own = self.lines[first][side as usize].over(self.lines[at][side as usize]);
        let (mut strength, mut styled) = (0, Line::default());
        for area in &cell.areas {
            let outer = match side {
                Side::Left => col <= area.cols.start,
                Side::Right => col + 1 >= area.cols.end,
                Side::Top => row <= area.rows.start,
                Side::Bottom => row + 1 >= area.rows.end,
            };
            let which = match side {
                _ if outer => side as usize,
                Side::Left | Side::Right => 4,
                Side::Top | Side::Bottom => 5,
            };
            let line = style.parts[area.part].lines[which];
            if line.said() && !styled.said() {
                strength = area.part;
            }
            styled = styled.over(line);
        }
        Some((if own.said() { usize::MAX } else { strength }, own.over(styled)))
    }

    /// The line between two places, or at the edge of the table where there is only one: what a cell
    /// itself says goes before the style, and of two that say as much, the wider.
    fn between(
        &self,
        style: &TableStyle,
        before: Option<((usize, usize), Side)>,
        after: Option<((usize, usize), Side)>,
    ) -> Option<Drawn> {
        let of = |place: Option<((usize, usize), Side)>| place.map(|((row, col), _)| self.of[row * self.cols + col]);
        if let (Some(before), Some(after)) = (of(before), of(after))
            && before == after
        {
            return None;
        }
        let sides = [before, after].into_iter().flatten().filter_map(|(at, side)| self.side(style, at, side));
        let weighed = sides.map(|(strength, line)| {
            let drawn = line.drawn();
            ((strength, drawn.map_or(-1.0, |(width, _)| width)), drawn)
        });
        weighed.reduce(|best, next| if next.0 >= best.0 { next } else { best })?.1
    }

    /// The lines over and under each row, and those left and right of each column, by row.
    fn borders(&self, style: &TableStyle) -> (Vec<Option<Drawn>>, Vec<Option<Drawn>>) {
        let (mut flat, mut upright) = (Vec::new(), Vec::new());
        for row in 0..=self.rows {
            for col in 0..self.cols {
                let over = row.checked_sub(1).map(|row| ((row, col), Side::Bottom));
                let under = (row < self.rows).then_some(((row, col), Side::Top));
                flat.push(self.between(style, over, under));
            }
        }
        for row in 0..self.rows {
            for col in 0..=self.cols {
                let left = col.checked_sub(1).map(|col| ((row, col), Side::Right));
                let right = (col < self.cols).then_some(((row, col), Side::Left));
                upright.push(self.between(style, left, right));
            }
        }
        (flat, upright)
    }
}

/// The runs of alike lines among the lines of one row or column: where each starts and ends.
fn runs(lines: impl Iterator<Item = Option<Drawn>>) -> Vec<(Range<usize>, Drawn)> {
    let mut found: Vec<(Range<usize>, Drawn)> = Vec::new();
    for (at, line) in lines.enumerate() {
        let Some(line) = line else { continue };
        match found.last_mut() {
            Some((run, same)) if run.end == at && *same == line => run.end = at + 1,
            _ => found.push((at..at + 1, line)),
        }
    }
    found
}

/// The heights of a table's rows: what the file gives each, and the rest of what it gives the whole
/// table shared among those whose words need more, by how much they need. `needs` are the rows a cell
/// takes and how high it has to be.
fn row_heights(said: &[f32], whole: f32, needs: &[(Range<usize>, f32)]) -> Vec<f32> {
    let mut needed = said.to_vec();
    for (rows, need) in needs.iter().filter(|(rows, _)| rows.len() == 1) {
        needed[rows.start] = needed[rows.start].max(*need);
    }
    for (rows, need) in needs.iter().filter(|(rows, _)| rows.len() > 1) {
        let there: f32 = needed[rows.clone()].iter().sum();
        needed[rows.end - 1] += (need - there).max(0.0);
    }
    let more = whole - said.iter().sum::<f32>();
    let short: f32 = needed.iter().zip(said).map(|(needed, said)| needed - said).sum();
    if more <= whole * 0.005 {
        return said.to_vec();
    }
    if short <= 0.0 {
        // Nothing says why the whole is higher: the rows are right, unless they have no height at all.
        let none = said.iter().all(|height| *height <= 0.0);
        return if none { vec![whole / said.len().max(1) as f32; said.len()] } else { said.to_vec() };
    }
    // Words measured here may come out a little lower or higher than where the table was made.
    let share = if short >= more / 2.0 { more / short } else { 1.0 };
    said.iter().zip(&needed).map(|(said, needed)| said + (needed - said) * share).collect()
}

/// How high an empty cell is, in points: its lines are as high as letters typed there would be.
fn empty_height(cell: Node) -> f64 {
    let lines = child(cell, "txBody").into_iter().flat_map(|body| children(body, "p"));
    let sizes = lines.map(|line| child(line, "endParaRPr").and_then(|end| num(end, "sz")).unwrap_or(1_800.0) / 100.0);
    sizes.filter(|size| size.is_finite()).map(|size| size.clamp(0.0, 4_000.0) * SINGLE).sum()
}

/// The longest path of a picture in a table: each cell and style may hold its own copy.
const LONGEST_PICTURE_PATH: usize = 1_024;

/// A fill with its picture named by its path, from the links of the part it is in.
fn with_path(fill: Fill, rels: &Rels) -> Fill {
    match fill {
        Fill::Picture(id, shown) => {
            let path = rels.get(&id).map(|(_, path)| path).filter(|path| path.len() <= LONGEST_PICTURE_PATH);
            Fill::Picture(path.cloned().unwrap_or_default(), shown)
        }
        other => other,
    }
}

/// About how much smaller words have to be to fit their box, for when no more can be laid out: each
/// letter is taken to be as wide as wide ones are.
fn guessed_share(object: &Object) -> f32 {
    let (Some(frame), ObjectKind::Text { text, style, spans, .. }) = (object.frame, &object.kind) else { return 1.0 };
    let [left, top, right, bottom] = style.margins.unwrap_or_default();
    let (w, h) = (frame.w - left - right, frame.h - top - bottom);
    let sizes = spans.iter().filter_map(|span| span.style.size).chain(style.size);
    let size = sizes.fold(1.0, f32::max);
    let long = |words: &str| {
        let letters = words.chars().map(|c| match c {
            '\0'..='\x7f' => 0.6,
            '\u{80}'..='\u{10ff}' => 0.75,
            _ => 1.0,
        });
        letters.sum::<f32>() * size
    };
    let widest = text.split_whitespace().map(long).fold(0.0, f32::max);
    let lines: Vec<f32> = text.lines().map(long).collect();
    let line = style.line_height.unwrap_or(1.2).max(1.2) * size;
    let mut share = 1.0;
    let fits = |share: f32| {
        // (Lines end where a word does, so not all of the width is used.)
        let rows: f32 = lines.iter().map(|long| (long * share / (w * 0.8)).ceil().max(1.0)).sum();
        widest * share <= w && rows * line * share <= h
    };
    while share > SMALLEST && !fits(share) {
        share = (share * 0.9).max(SMALLEST);
    }
    share
}

/// Makes the words of a text object smaller, all of them by the same share.
pub(super) fn resize_words(object: &mut Object, share: f32) {
    let ObjectKind::Text { style, spans, paragraphs, .. } = &mut object.kind else { return };
    sp_model::paragraphs::scale(paragraphs, share);
    let sizes = [&mut style.size, &mut style.letter_spacing, &mut style.paragraph_spacing];
    let own = spans.iter_mut().map(|span| &mut span.style.size);
    sizes.into_iter().chain(own).flatten().for_each(|size| *size *= share);
}

/// How a cell's words are turned: written down or up its side.
fn cell_side(vert: Option<&str>) -> f32 {
    match vert {
        // Letters under each other can't be shown: they run down the side.
        Some("wordArtVert" | "wordArtVertRtl") => 90.0,
        vert => written_on_side(vert),
    }
}

/// A straight line from one place to another, as a thin box.
fn straight(name: &str, (x, y): (f32, f32), (to_x, to_y): (f32, f32), width: f32, colour: Rgba) -> Object {
    let width = width.max(1.0);
    let (dx, dy) = (to_x - x, to_y - y);
    let (middle_x, middle_y) = (x + dx / 2.0, y + dy / 2.0);
    let (w, h, turn) = if dx == 0.0 {
        (width, dy.abs(), 0.0)
    } else if dy == 0.0 {
        (dx.abs(), width, 0.0)
    } else {
        (dx.hypot(dy), width, dy.atan2(dx).to_degrees())
    };
    let mut object = base_object(name, SlideRect { x: middle_x - w / 2.0, y: middle_y - h / 2.0, w, h });
    object.fill = Some(colour);
    object.rotation = turn;
    object
}

impl<'p> Reader<'p> {
    /// The table styles the deck holds, read once.
    fn table_styles(&self) -> &Styles<'p> {
        self.tables.styles.get_or_init(|| {
            let Some(path) = related(&self.rels("ppt/presentation.xml"), "tableStyles") else {
                return Styles::default();
            };
            let Some(document) = self.doc_to_keep(&path) else { return Styles::default() };
            let by_id = children(document.root_element(), "tblStyle")
                .filter_map(|style| Some((style.attribute("styleId")?.to_ascii_uppercase(), style.id())))
                .collect();
            Styles { document: Some(document), by_id, rels: self.rels(&path) }
        })
    }

    /// Whether so many words may still be measured.
    fn may_measure(&self, words: &str) -> bool {
        let (mut now, most) = (self.counts.now.get(), self.counts.most.measured);
        now.measured = now.measured.saturating_add(words.len() + BOX);
        self.counts.now.set(now);
        now.measured <= most && self.counts.goes_on()
    }

    /// Lays out the words of a text object as they will be drawn, and answers what is asked of them.
    fn measured<T>(
        &self,
        object: &Object,
        scaling: Scaling,
        ask: impl Fn(&mut sp_render::Fonts, &sp_render::MeasuredWords) -> T,
    ) -> Option<T> {
        let mut object = object.clone();
        let ObjectKind::Text { text, style, .. } = &mut object.kind else { return None };
        if !self.may_measure(text) {
            return None;
        }
        style.scaling = Some(scaling);
        let mut kept = self.tables.measure.borrow_mut();
        let measure =
            kept.get_or_insert_with(|| Measure { fonts: sp_render::Fonts::new(), theme: sp_model::Theme::builtin() });
        let mut answer = None;
        sp_render::measure_words(&mut measure.fonts, &Slide::new(vec![object]), &measure.theme, &mut |fonts, words| {
            answer = Some(ask(fonts, &words));
            true
        });
        answer
    }

    /// How wide the longest line of a text object is, unbroken. `None` when no more can be measured.
    pub(super) fn longest_line(&self, object: &Object) -> Option<f32> {
        self.measured(object, Scaling::None, sp_render::longest_line)
    }

    /// How many times as large the words of a text object could be, bent by these lines. `None` if they
    /// can't be bent, or no more can be measured.
    pub(super) fn words_bend(&self, object: &Object, lines: &sp_model::Outline) -> Option<f64> {
        self.measured(object, Scaling::None, |fonts, words| sp_render::words_bend(fonts, words, lines)).flatten()
    }

    /// Leaves out the empty lines above and below words that are made smaller to fit their box, when
    /// they don't all fit it at about their size: the lines would take room from the words.
    pub(super) fn leave_out_lines_that_only_shrink(&self, object: &mut Object) {
        let ObjectKind::Text { text, spans, style, paragraphs } = &object.kind else { return };
        if style.scaling != Some(Scaling::TextDown) {
            return;
        }
        let Some(kept) = without_lines_around(text, spans, paragraphs) else { return };
        let fits = |fonts: &mut sp_render::Fonts, words: &sp_render::MeasuredWords| {
            // (PowerPoint fills the box to its edge, and another typeface is a little higher.)
            sp_render::words_fit_at(fonts, words, words.size * sp_render::SHRINK_STEP * sp_render::SHRINK_STEP)
        };
        if self.measured(object, Scaling::None, fits) != Some(true)
            && let ObjectKind::Text { text, spans, paragraphs, .. } = &mut object.kind
        {
            (*text, *spans, *paragraphs) = kept;
        }
    }

    /// Words that all fit their box at their size or nearly, with a long line broken, keep it. Ours would be
    /// made smaller, to keep the line on one row as a song's is. (One but a little too long is: it may be
    /// on one row there, in nearly the same typeface. So is a line on its own, as a title is: breaking
    /// it for a wider typeface looks worse than making it smaller.)
    pub(super) fn keep_the_size_of_words_that_fit(&self, object: &mut Object) {
        let ObjectKind::Text { text, style, .. } = &object.kind else { return };
        if style.scaling != Some(Scaling::TextDown) || !text.trim().contains('\n') {
            return;
        }
        let one_row_costs_much = |fonts: &mut sp_render::Fonts, words: &sp_render::MeasuredWords| {
            let [left, _, right, _] = words.look.margins.map(|margin| margin.max(0.0));
            let room = (words.rect.w - left - right).max(1.0);
            let line = sp_render::longest_line(fonts, words);
            line * NEARLY_ONE_ROW > room && line * NEVER_ONE_ROW < room
        };
        // (PowerPoint fills the box to its edge, and another typeface is a little higher.)
        if self.measured(object, Scaling::None, one_row_costs_much) == Some(true)
            && let Some(Some(share)) = self.share_that_fits(object, NEARLY_ONE_ROW)
        {
            resize_words(object, share);
            if let ObjectKind::Text { style, .. } = &mut object.kind {
                style.scaling = Some(Scaling::None);
            }
        }
    }

    /// The share of their size, `lowest` or more, at which words fit their box. `Some(None)` when they
    /// don't even then, and `None` when no more can be measured.
    pub(super) fn share_that_fits(&self, object: &Object, lowest: f32) -> Option<Option<f32>> {
        let fits = self.measured(object, Scaling::None, |fonts, words| {
            let ObjectKind::Text { text, .. } = &words.object.kind else { return None };
            let mut share = 1.0;
            while !sp_render::words_fit_at(fonts, words, words.size * share) {
                if share <= lowest {
                    return Some(None);
                }
                if !self.may_measure(text) {
                    return None;
                }
                let step = if share > A_LITTLE_SMALLER { sp_render::SHRINK_STEP } else { 0.9 };
                share = (share * step).max(lowest);
            }
            Some(Some(share))
        });
        fits.flatten()
    }

    /// The share of their size at which the longest word of a text object is no wider than its box, however
    /// high that is. `None` when no more can be measured.
    pub(super) fn share_that_fits_across(&self, object: &Object) -> Option<f32> {
        let mut high = object.clone();
        high.frame.as_mut()?.h = VERY_HIGH;
        Some(self.share_that_fits(&high, SMALLEST)?.unwrap_or(SMALLEST))
    }

    /// How high a box must be for its words, with its margins. `None` when no more can be measured.
    pub(super) fn height_of(&self, object: &Object) -> Option<f32> {
        let mut high = object.clone();
        high.frame.as_mut()?.h = VERY_HIGH;
        self.measured(&high, Scaling::ContainerUpOrDown, |_, words| words.rect.h).filter(|high| high.is_finite())
    }

    /// How a cell's words fit their box: the share of their size they are to have, and how much higher
    /// their row then has to be. `None` when no more can be measured.
    fn fitted(&self, text: &Object) -> Option<(f32, f32)> {
        if text.rotation != 0.0 {
            return Some((self.share_that_fits(text, SMALLEST)?.unwrap_or(SMALLEST), 0.0));
        }
        if let Some(share) = self.share_that_fits(text, A_LITTLE_SMALLER)? {
            return Some((share, 0.0));
        }
        // Too many for the row, or a word too long for the column, which no height helps.
        let there = text.frame?.h;
        let mut high = text.clone();
        high.frame.as_mut()?.h = VERY_HIGH;
        let share = self.share_that_fits(&high, SMALLEST)?.unwrap_or(SMALLEST);
        resize_words(&mut high, share);
        let need = self.measured(&high, Scaling::ContainerUpOrDown, |_, words| words.rect.h)?;
        let more = need - there;
        Some((share, if more.is_finite() { more.max(0.0) } else { 0.0 }))
    }
}

impl SlideCx<'_, '_> {
    /// The fill a style's part or background has: its own, or one of the theme's.
    fn styled_fill(&self, holder: Node, rels: &Rels) -> Option<Fill> {
        if let Some(fill) = child(holder, "fill") {
            return read_fill(fill, &self.colours()).map(|fill| with_path(fill, rels));
        }
        let reference = child(holder, "fillRef")?;
        let nth = (num(reference, "idx")? as usize).checked_sub(1)?;
        let fill = self.theme_fill("fillStyleLst", nth, reference)?;
        let pictured = matches!(fill, Fill::Picture(..));
        Some(if pictured { with_path(fill, &self.reader.rels(&self.theme.path)) } else { fill })
    }

    /// Reads a style from a part with these links.
    fn table_style(&self, style: Node, rels: &Rels) -> TableStyle {
        self.reader.counts.add(|now| &mut now.again, style.descendants().len());
        let colours = self.colours();
        let line = |holder: Node| {
            if let Some(ln) = child(holder, "ln") {
                return Line::read(ln, &colours);
            }
            let Some(reference) = child(holder, "lnRef") else { return Line::default() };
            let nth = num(reference, "idx").unwrap_or(0.0) as usize;
            let width = nth.checked_sub(1).map(|nth| self.theme.lines.get(nth).copied().unwrap_or(ONE_POINT));
            let colour = width.and_then(|_| colours.inside(reference));
            let made = colour.and_then(|colour| self.theme_line(nth as f64, colour));
            Line { width, colour: Some(made.map(|(_, colour)| colour)) }
        };
        let mut parts: Vec<Part> = PARTS.iter().map(|_| Part::default()).collect();
        for element in style.children().filter(Node::is_element) {
            let Some(at) = PARTS.iter().position(|name| is(element, name)) else { continue };
            let part = &mut parts[at];
            if let Some(words) = child(element, "tcTxStyle") {
                let on = |name| match words.attribute(name) {
                    Some("on") => Some(true),
                    Some("off") => Some(false),
                    _ => None,
                };
                part.words.bold = on("b");
                part.words.italic = on("i");
                let reference = child(words, "fontRef");
                part.words.colour = colours.inside(words).or_else(|| colours.inside(reference?));
                part.words.font = match child(words, "font").and_then(|font| child(font, "latin")).and_then(font_in) {
                    Some(name) if !name.is_empty() && !name.starts_with('+') => Some(name.to_owned()),
                    _ => match reference.and_then(|r| r.attribute("idx")) {
                        Some("major") => Some(self.theme.major.clone()),
                        Some("minor") => Some(self.theme.minor.clone()),
                        _ => None,
                    }
                    .filter(|name| !name.is_empty()),
                };
            }
            if let Some(looks) = child(element, "tcStyle") {
                part.fill = self.styled_fill(looks, rels);
                for side in child(looks, "tcBdr").into_iter().flat_map(|all| all.children()).filter(Node::is_element) {
                    if let Some(which) = LINES.iter().position(|name| is(side, name)) {
                        part.lines[which] = line(side);
                    }
                }
            }
        }
        TableStyle { background: child(style, "tblBg").and_then(|holder| self.styled_fill(holder, rels)), parts }
    }

    /// The style a table names: the file's, or else a built-in one, or else plain lines.
    fn style_of_table(&mut self, properties: Option<Node>, parts: &Parts) -> Rc<TableStyle> {
        if let Some(own) = properties.and_then(|p| child(p, "tableStyle")) {
            return Rc::new(self.table_style(own, parts.rels));
        }
        let id = properties.and_then(|p| child(p, "tableStyleId")).and_then(|id| id.text()).unwrap_or("").trim();
        let styles = self.reader.table_styles();
        let which = match styles.by_id.get(&id.to_ascii_uppercase()) {
            Some(at) => Which::InTheFile(*at),
            None => Which::BuiltIn(table_styles::known(id).unwrap_or(table_styles::GRID)),
        };
        if let Some(read) = self.table_looks.get(&which) {
            return read.clone();
        }
        let style = match which {
            Which::InTheFile(at) => {
                let held = styles.document.as_ref().and_then(|document| document.get_node(at));
                held.map(|style| self.table_style(style, &styles.rels))
            }
            Which::BuiltIn(id) => {
                let written = table_styles::built_in(id).unwrap_or_default();
                parse(&written).map(|document| self.table_style(document.root_element(), &Rels::new()))
            }
        };
        let style = style
            .unwrap_or_else(|| TableStyle { background: None, parts: PARTS.iter().map(|_| Part::default()).collect() });
        let style = Rc::new(style);
        self.table_looks.insert(which, style.clone());
        style
    }

    /// Puts a box with a fill (its picture named by its path) on the slide, unless there is nothing to
    /// see of it.
    fn filled_box(&mut self, name: &str, frame: SlideRect, fill: &Fill) {
        let object = match fill {
            Fill::None => return,
            Fill::Solid(colour) | Fill::Gradient(colour, _) => {
                let mut object = base_object(name, frame);
                object.fill = Some(*colour);
                if let Fill::Gradient(_, gradient) = fill {
                    object.gradient = Some(gradient.clone());
                }
                Some(object)
            }
            Fill::Picture(path, shown) => self.picture_object(name, frame, path, *shown),
        };
        match object {
            Some(object) => self.put(object),
            None => self.flag(t("notices.pptx.picture_unread", "a picture couldn't be read")),
        }
    }

    /// A table. False when it is too large to read.
    pub(super) fn table(&mut self, frame: Node, table: Node, boxed: [f64; 4], parts: &Parts, place: Place) -> bool {
        let properties = child(table, "tblPr");
        let rows = children(table, "tr").count();
        let columns = child(table, "tblGrid").map_or(0, |grid| children(grid, "gridCol").count());
        let columns = if columns > 0 {
            columns
        } else {
            children(table, "tr").map(|row| children(row, "tc").count()).max().unwrap_or(0)
        };
        let places = rows.saturating_mul(columns);
        // (Counted before anything is made for them: a few letters can say a row or a column.)
        if places > MOST_CELLS || !self.reader.counts.add(|now| &mut now.shapes, places) {
            return false;
        }
        if places == 0 {
            return true;
        }
        let style = self.style_of_table(properties, parts);
        let (grid, under) = Grid::read(table, columns, rows, &self.colours());
        // Words under a cell that spreads over theirs aren't seen in PowerPoint either.
        under.iter().for_each(|cell| count_words(*cell, -1, &mut self.letters));

        // Where the columns and rows start and end, in whole units: boxes side by side then meet
        // without a gap to see between them.
        let g = self.geometry;
        let whole = g.rect(place.apply(boxed));
        let mut widths: Vec<f64> = child(table, "tblGrid")
            .into_iter()
            .flat_map(|grid| children(grid, "gridCol"))
            .map(|column| amount(column, "w").unwrap_or(0.0))
            .collect();
        widths.resize(columns, 0.0);
        if widths.iter().sum::<f64>() <= 0.0 {
            widths.fill(boxed[2] / columns as f64);
        }
        let to_left = properties.and_then(|p| flag(p, "rtl")) == Some(true);
        if to_left {
            widths.reverse();
        }
        let ends = |start: f32, sizes: &[f32]| {
            let mut at = start;
            let mut ends = vec![start.round()];
            ends.extend(sizes.iter().map(|size| {
                at += size;
                at.round()
            }));
            ends
        };
        let widths: Vec<f32> = widths.iter().map(|w| g.units(w * place.sx)).collect();
        let xs = ends(whole.x, &widths);
        let across = |cols: &Range<usize>| {
            if to_left { (xs[columns - cols.end], xs[columns - cols.start]) } else { (xs[cols.start], xs[cols.end]) }
        };
        let rect = |cell: &TableCell, ys: &[f32]| {
            let ((left, right), (top, bottom)) = (across(&cell.cols), (ys[cell.rows.start], ys[cell.rows.end]));
            SlideRect { x: left, y: top, w: (right - left).max(1.0), h: (bottom - top).max(1.0) }
        };

        // The cells' words, first in the rows as the file has them.
        let said: Vec<f32> =
            children(table, "tr").map(|row| g.units(amount(row, "h").unwrap_or(0.0) * place.sy)).collect();
        let ys = ends(whole.y, &said);
        let mut words: Vec<Option<Object>> = Vec::with_capacity(grid.cells.len());
        let mut needs = Vec::new();
        for cell in &grid.cells {
            if !self.reader.counts.goes_on() {
                return true;
            }
            let text = self.cell_words(cell, &style, parts, rect(cell, &ys));
            let need = match &text {
                Some(text) if text.rotation == 0.0 => {
                    self.reader.measured(text, Scaling::ContainerUpOrDown, |_, words| words.rect.h)
                }
                Some(_) => None,
                None => {
                    let margins = cell_margins(child(cell.node, "tcPr"));
                    Some(g.points(empty_height(cell.node)) + g.units(margins[1] + margins[3]))
                }
            };
            needs.extend(need.filter(|need| need.is_finite()).map(|need| (cell.rows.clone(), need)));
            words.push(text);
        }
        let mut heights = row_heights(&said, whole.h, &needs);
        // Words that still have too little room.
        let mut small = false;
        for (cell, text) in grid.cells.iter().zip(&mut words) {
            let Some(text) = text else { continue };
            let there: f32 = heights[cell.rows.clone()].iter().sum();
            // (Half a unit more: a row made just as high as its words need is high enough.)
            let frame = |more: f32| SlideRect { h: there.max(1.0) + more, ..rect(cell, &ys) };
            text.frame = Some(if text.rotation != 0.0 { on_its_side(frame(0.0)) } else { frame(0.5) });
            let (share, more) = self.reader.fitted(text).unwrap_or_else(|| {
                // What the guess leaves is made to fit as it is drawn, as far as that goes.
                if let ObjectKind::Text { style, .. } = &mut text.kind {
                    style.scaling = Some(Scaling::TextDown);
                }
                (guessed_share(text), 0.0)
            });
            if share < 1.0 {
                resize_words(text, share);
            }
            small |= share < MUCH_SMALLER;
            heights[cell.rows.end - 1] += more;
        }
        if small {
            self.flag(t("notices.pptx.table_small", "some words in a table came in very small"));
        }
        let ys = ends(whole.y, &heights);

        // What is put on the slide: the table's background, its cells row by row, and its lines on top.
        let name = Some(name_of(frame)).filter(|name| !name.trim().is_empty() && placeholder_of(frame).is_none());
        let name = name.unwrap_or_else(|| t("notices.pptx.table", "Table").to_owned());
        // (A style's fill is the same one for all the cells that have it.)
        let own = |properties: Option<Node>| {
            properties.and_then(|p| read_fill(p, &self.colours())).map(|fill| Cow::Owned(with_path(fill, parts.rels)))
        };
        let fills: Vec<Cow<Fill>> = grid
            .cells
            .iter()
            .map(|cell| {
                let styled = || cell.areas.iter().find_map(|area| style.parts[area.part].fill.as_ref());
                own(child(cell.node, "tcPr")).or_else(|| styled().map(Cow::Borrowed)).unwrap_or(Cow::Owned(Fill::None))
            })
            .collect();
        let background = own(properties).or_else(|| style.background.as_ref().map(Cow::Borrowed));
        let covers = |fill: &Fill| match fill {
            Fill::Solid(colour) => colour.a == 255,
            Fill::Gradient(from, gradient) => gradient.colours(*from).all(|(_, colour)| colour.a == 255),
            Fill::None | Fill::Picture(..) => false,
        };
        if let Some(fill) = background.filter(|_| !fills.iter().all(|fill| covers(fill))) {
            let frame =
                SlideRect { x: xs[0], y: ys[0], w: (xs[columns] - xs[0]).max(1.0), h: (ys[rows] - ys[0]).max(1.0) };
            let named = tf("notices.pptx.table_background", "{table}, background", &[("table", &name)]);
            self.filled_box(&named, frame, &fill);
        }
        for ((cell, text), fill) in grid.cells.iter().zip(words).zip(&fills) {
            let frame = rect(cell, &ys);
            let (row, column) = ((cell.rows.start + 1).to_string(), (cell.cols.start + 1).to_string());
            let named = tf(
                "notices.pptx.table_cell",
                "{table}, row {row}, column {column}",
                &[("table", &name), ("row", &row), ("column", &column)],
            );
            let Some(mut text) = text else {
                self.filled_box(&named, frame, fill);
                continue;
            };
            let turned = text.rotation != 0.0;
            match &**fill {
                Fill::Solid(colour) => text.fill = Some(*colour),
                Fill::Gradient(from, gradient) if !turned => {
                    (text.fill, text.gradient) = (Some(*from), Some(gradient.clone()));
                }
                other => self.filled_box(&named, frame, other),
            }
            text.name = named;
            text.frame = Some(if turned { on_its_side(frame) } else { frame });
            self.put(text);
        }
        self.table_lines(&grid, &style, &name, (&xs, &ys), to_left);
        true
    }

    /// A cell's words as a text object, in the look the table's style gives them and the cell's own
    /// margins, and turned if they are written up or down its side.
    fn cell_words(&mut self, cell: &TableCell, style: &TableStyle, parts: &Parts, frame: SlideRect) -> Option<Object> {
        let mut look = Level::default();
        for area in cell.areas.iter().rev() {
            look.follow(&style.parts[area.part].words);
        }
        self.cell_look = Some(look);
        let text = self.text(&[cell.node], None, parts, frame);
        self.cell_look = None;
        let Words { object: mut text, .. } = text?;
        let properties = child(cell.node, "tcPr");
        let side = cell_side(properties.and_then(|p| p.attribute("vert")));
        if let ObjectKind::Text { style, .. } = &mut text.kind {
            let margins = cell_margins(properties).map(|margin| self.geometry.units(margin));
            style.margins = Some(margins_on_side(margins, side));
            style.valign = Some(match properties.and_then(|p| p.attribute("anchor")) {
                Some("ctr") => VAlign::Middle,
                Some("b") => VAlign::Bottom,
                _ => VAlign::Top,
            });
            style.scaling = Some(Scaling::None);
        }
        text.rotation = side;
        if side != 0.0 {
            text.frame = Some(on_its_side(frame));
        }
        Some(text)
    }

    /// The table's borders, and the lines across its cells.
    fn table_lines(&mut self, grid: &Grid, style: &TableStyle, name: &str, (xs, ys): (&[f32], &[f32]), to_left: bool) {
        let (rows, cols) = (grid.rows, grid.cols);
        let (flat, upright) = grid.borders(style);
        let g = self.geometry;
        let wide = |width: f64| g.units(width).max(1.0);
        let x = |col: usize| if to_left { xs[cols - col] } else { xs[col] };
        // Half of the widest line that ends or passes where lines meet: the others reach as far.
        let corner = |row: usize, col: usize| {
            let above = row.checked_sub(1).and_then(|row| upright[row * (cols + 1) + col]);
            let below = (row < rows).then(|| upright[row * (cols + 1) + col]).flatten();
            [above, below].into_iter().flatten().map(|(width, _)| wide(width) / 2.0).fold(0.0, f32::max)
        };
        let mut lines: Vec<Placed> = Vec::new();
        for row in 0..=rows {
            for (run, line) in runs(flat[row * cols..(row + 1) * cols].iter().copied()) {
                let out = if to_left { -1.0 } else { 1.0 };
                let from = x(run.start) - out * corner(row, run.start);
                let to = x(run.end) + out * corner(row, run.end);
                lines.push(((from, ys[row]), (to, ys[row]), line));
            }
        }
        for col in 0..=cols {
            for (run, line) in runs((0..rows).map(|row| upright[row * (cols + 1) + col])) {
                lines.push(((x(col), ys[run.start]), (x(col), ys[run.end]), line));
            }
        }
        for cell in &grid.cells {
            let [.., down, up] = grid.lines[cell.rows.start * cols + cell.cols.start];
            let (left, right) = (x(cell.cols.start), x(cell.cols.end));
            let (left, right) = (left.min(right), left.max(right));
            let (top, bottom) = (ys[cell.rows.start], ys[cell.rows.end]);
            lines.extend(down.drawn().map(|line| ((left, top), (right, bottom), line)));
            lines.extend(up.drawn().map(|line| ((left, bottom), (right, top), line)));
        }
        for (at, (from, to, (width, colour))) in lines.into_iter().enumerate() {
            if from == to {
                continue;
            }
            let number = (at + 1).to_string();
            let named = tf("notices.pptx.table_line", "{table}, line {n}", &[("table", name), ("n", &number)]);
            self.put(straight(&named, from, to, wide(width), colour));
        }
    }
}

/// A cell's margins in EMU: left, top, right and bottom.
fn cell_margins(properties: Option<Node>) -> [f64; 4] {
    [("marL", 91_440.0), ("marT", 45_720.0), ("marR", 91_440.0), ("marB", 45_720.0)]
        .map(|(name, usual)| properties.and_then(|p| amount(p, name)).unwrap_or(usual))
}

#[cfg(test)]
mod tests;
