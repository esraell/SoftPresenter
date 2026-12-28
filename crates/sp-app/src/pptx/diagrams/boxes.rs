//! A diagram we have no picture of and don't lay out as it says: each of its main points in a box of
//! its own, with what is under it, evenly placed and in the diagram's colours.

use super::colours::{PartColours, contrast, letters_on, over};
use super::*;

/// The most boxes made. With more main points than this, all are in one.
const MOST_BOXES: usize = 60;

/// The sizes tried for the words, in points: one for all boxes, the largest at which they all fit. Under
/// [`SMALLEST_READ`] only where there is no room.
const SIZES: [f64; 21] = [
    65.0, 54.0, 48.0, 40.0, 36.0, 32.0, 28.0, 24.0, 20.0, 18.0, 16.0, 14.0, 12.0, 11.0, 10.0, 9.0, 8.0, 7.0, 6.0, 5.0,
    4.0,
];
const SMALLEST_READ: f64 = 12.0;

/// How large the words under a main point are against its own.
const UNDER_A_POINT: f64 = 0.8;

/// The room between boxes, against the shorter side of the diagram.
const BETWEEN: f64 = 0.04;

/// How high a box of a main point alone may be against its width.
const HIGHEST_ALONE: f64 = 0.6;

/// One row of a box's words, as it is written: how many letters it has, how many its longest word has,
/// and how deep it is under the main point, whose own rows are 0.
struct Row {
    letters: usize,
    longest: usize,
    deep: usize,
    /// The size somebody gave its letters, in points.
    given: Option<f64>,
}

impl Row {
    fn main(&self) -> bool {
        self.deep == 0
    }

    /// How large its letters are when the main points' are `size`.
    fn size(&self, size: f64) -> f64 {
        let usual = if self.main() { size } else { (size * UNDER_A_POINT).max(size.min(SMALLEST_READ)) };
        self.given.map_or(usual, |given| given.max(SMALLEST_READ).min(size))
    }
}

/// The largest of [`SIZES`] at which the rows fit a box this wide and high, in points, going by how wide
/// letters mostly are.
fn guessed(rows: &[Row], wide: f64, high: f64) -> usize {
    let (wide, high) = ((wide - 15.0).max(1.0), (high - 8.0).max(1.0));
    let fits = |size: &f64| {
        let mut need = 0.0;
        rows.iter().all(|row| {
            let size = row.size(*size);
            need += (row.letters as f64 * 0.52 * size / wide).ceil().max(1.0) * size * SINGLE;
            row.longest as f64 * 0.6 * size <= wide && need <= high
        })
    };
    SIZES.iter().position(fits).unwrap_or(SIZES.len() - 1)
}

/// How the boxes stand: how many beside each other, how large each is, and the size of the words we
/// guess they have room for. All in points.
struct Grid {
    columns: usize,
    wide: f64,
    high: f64,
    size: usize,
}

fn grid(boxes: &[Vec<Row>], wide: f64, high: f64, gap: f64) -> Grid {
    let alone = boxes.iter().flatten().all(Row::main);
    let with = |columns: usize| {
        let rows = boxes.len().div_ceil(columns);
        let share = |whole: f64, parts: usize| ((whole - gap * (parts - 1) as f64) / parts as f64).max(1.0);
        let (wide, mut high) = (share(wide, columns), share(high, rows));
        if alone {
            high = high.min(wide * HIGHEST_ALONE);
        }
        let size = boxes.iter().map(|rows| guessed(rows, wide, high)).max().unwrap_or(0);
        // Of those with letters as large, the one with the largest blocks.
        let shape = -wide.min(high / HIGHEST_ALONE);
        (Grid { columns, wide, high, size }, shape)
    };
    let all = (1..=boxes.len().max(1)).map(with);
    let best = all.min_by(|(a, shape_a), (b, shape_b)| a.size.cmp(&b.size).then(shape_a.total_cmp(shape_b)));
    best.map_or(Grid { columns: 1, wide, high, size: SIZES.len() - 1 }, |(grid, _)| grid)
}

/// Gives a box's words the sizes they have when the main points' is `size` points. A main point with
/// others under it is bold; what is under those is set in by its depth.
fn give_sizes(object: &mut Object, rows: &[Row], size: f64, geometry: &Geometry) {
    let ObjectKind::Text { text, style, spans, paragraphs } = &mut object.kind else { return };
    let units = |row: &Row| geometry.points(row.size(size)).max(1.0);
    let mixed = rows.iter().any(|row| !row.main());
    // (The box has the look of the rows with the most letters.)
    let Some(most) = rows.iter().max_by_key(|row| (row.main() != mixed, row.letters)) else { return };
    style.size = Some(units(most));
    spans.clear();
    let mut from = 0;
    for (line, row) in text.split('\n').zip(rows) {
        let long = line.chars().count();
        let bold = (row.main() && mixed).then_some(700);
        let own = Some(units(row)).filter(|own| Some(*own) != style.size);
        if long > 0 && (bold.is_some() || own.is_some()) {
            let look = sp_model::SpanStyle { size: own, weight: bold, ..Default::default() };
            spans.push(sp_model::TextSpan::new(from, from + long, look));
        }
        from += long + 1;
    }
    // (Lines that are alike in the box's words have no looks of their own yet.)
    if paragraphs.is_empty() && rows.iter().any(|row| row.deep > 1) && text.split('\n').count() == rows.len() {
        paragraphs.resize(rows.len(), ParagraphStyle::default());
    }
    // These lengths go by the size of the letters. (No `hang` is the room a dot has.)
    for (own, row) in paragraphs.iter_mut().zip(rows) {
        let further = row.deep.saturating_sub(1).min(4) as f32;
        own.indent = (further > 0.0).then_some(further * units(row));
        own.hang = None;
    }
}

impl SlideCx<'_, '_> {
    /// Puts a diagram's points on the slide in boxes, over the frame `boxed` (in EMU, on the slide).
    /// False when there are none that can be read.
    pub(in crate::pptx) fn diagram_in_boxes(
        &mut self,
        data: &Document,
        colours: Option<&Document>,
        points: &[PointWords],
        parts: &Parts,
        name: &str,
        boxed: [f64; 4],
    ) -> bool {
        let mut groups: Vec<Vec<&PointWords>> = Vec::new();
        for point in points.iter().filter(|point| !point.lines.is_empty()) {
            match groups.last_mut() {
                Some(group) if point.depth > 1 && group[0].main == point.main => group.push(point),
                _ => groups.push(vec![point]),
            }
        }
        if groups.len() > MOST_BOXES {
            groups = vec![groups.concat()];
        }
        let rows_of = |group: &Vec<&PointWords>| -> Vec<Row> {
            let rows =
                group.iter().flat_map(|point| point.lines.iter().zip(&point.sizes).map(move |line| (point, line)));
            rows.flat_map(|(point, (line, given))| {
                line.split('\n').map(move |row| (point.depth.saturating_sub(1), *given, row))
            })
            .map(|(deep, given, row)| Row {
                letters: row.chars().count(),
                longest: row.split_whitespace().map(|word| word.chars().count()).max().unwrap_or(0),
                deep,
                given,
            })
            .collect()
        };
        let rows: Vec<Vec<Row>> = groups.iter().map(rows_of).collect();
        let [x, y, wide, high] = boxed;
        let gap = wide.min(high) * BETWEEN;
        let Grid { columns, wide: box_wide, high: box_high, size } =
            grid(&rows, wide / EMU_PER_POINT, high / EMU_PER_POINT, gap / EMU_PER_POINT);
        let (box_wide, box_high) = (box_wide * EMU_PER_POINT, box_high * EMU_PER_POINT);
        let looks = self.looks_of_boxes(data, colours, &groups);
        let backwards = data.descendants().any(|n| is(n, "dir") && n.attribute("val") == Some("rev"));
        let alone = rows.iter().flatten().all(Row::main);
        let down = groups.len().div_ceil(columns) as f64;
        let top = y + (high - down * box_high - (down - 1.0) * gap) / 2.0;
        let mut objects = Vec::new();
        for (nth, (group, (fill, line))) in groups.iter().zip(looks).enumerate() {
            let (row, column) = (nth / columns, nth % columns);
            // (The last row stands in the middle when it isn't full.)
            let across = columns.min(groups.len() - row * columns);
            let column = if backwards { across - 1 - column } else { column };
            let used = across as f64 * box_wide + (across - 1) as f64 * gap;
            let left = x + (wide - used) / 2.0 + column as f64 * (box_wide + gap);
            let place = [left, top + row as f64 * (box_high + gap), box_wide, box_high];
            let shape = words_of_box(group, alone);
            let frame = self.geometry.rect(place);
            let Some(Words { object: mut text, .. }) =
                parse(&shape).and_then(|shape| self.text(&[shape.root_element()], None, parts, frame))
            else {
                return false;
            };
            if let ObjectKind::Text { style, .. } = &mut text.kind {
                style.fill = Some(letters_on(fill));
                // (The main points of all boxes look the same.)
                style.weight = Some(if !alone && rows[nth].iter().all(Row::main) { 700 } else { 400 });
            }
            text.name = name.to_owned();
            text.fill = Some(fill);
            text.stroke = Some(StrokeLook { width: self.geometry.points(1.0).max(1.0), color: line });
            objects.push(text);
        }
        let size = self.size_that_fits(&mut objects, &rows, size);
        for (object, rows) in objects.iter_mut().zip(&rows) {
            give_sizes(object, rows, size, &self.geometry);
        }
        let any = !objects.is_empty();
        objects.into_iter().for_each(|object| self.put(object));
        any
    }

    /// The largest size at which the words of all boxes fit theirs, about where we guessed it.
    fn size_that_fits(&self, objects: &mut [Object], rows: &[Vec<Row>], guessed: usize) -> f64 {
        for size in SIZES.iter().skip(guessed.saturating_sub(2)) {
            let mut all_fit = true;
            for (object, rows) in objects.iter_mut().zip(rows) {
                give_sizes(object, rows, *size, &self.geometry);
                match self.reader.share_that_fits(object, 1.0) {
                    Some(fits) => all_fit = fits.is_some(),
                    // No more can be measured.
                    None => return SIZES[guessed],
                }
                if !all_fit {
                    break;
                }
            }
            if all_fit {
                return *size;
            }
        }
        SIZES[SIZES.len() - 1]
    }

    /// The fill and the line of each box: those of the shape the diagram has for its main point, if that
    /// is filled, or else of a diagram's usual one.
    fn looks_of_boxes(
        &self,
        data: &Document,
        colours: Option<&Document>,
        groups: &[Vec<&PointWords>],
    ) -> Vec<(Rgba, Rgba)> {
        let own = self.colours();
        let given = PartColours::read(colours, &own);
        let solid = |fill: Option<Fill>| match fill {
            Some(Fill::Solid(colour) | Fill::Gradient(colour, _)) => Some(colour),
            _ => None,
        };
        let behind = child(data.root_element(), "bg").and_then(|bg| solid(read_fill(bg, &own)));
        let slide = solid(self.behind.clone()).unwrap_or(Rgba::WHITE);
        let under = over(behind.unwrap_or(slide), slide);
        let shapes: HashMap<&str, Node> = children(data.root_element(), "ptLst")
            .flat_map(|list| children(list, "pt"))
            .filter(|point| point.attribute("type") == Some("pres"))
            .filter_map(|point| Some((point.attribute("modelId")?, point)))
            .collect();
        let mut shape_of: HashMap<&str, Vec<Node>> = HashMap::new();
        for link in children(data.root_element(), "cxnLst").flat_map(|list| children(list, "cxn")) {
            if link.attribute("type") == Some("presOf")
                && let (Some(point), Some(shape)) = (link.attribute("srcId"), link.attribute("destId"))
                && let Some(shape) = shapes.get(shape)
            {
                shape_of.entry(point).or_default().push(*shape);
            }
        }
        let filled = |shape: &Node| {
            let set = child(*shape, "prSet")?;
            let part = set.attribute("presStyleLbl").unwrap_or("");
            let count = |name| num(set, name).unwrap_or(0.0).max(0.0) as usize;
            let (nth, all) = (count("presStyleIdx"), count("presStyleCnt"));
            let own_fill = child(*shape, "spPr").and_then(|look| solid(read_fill(look, &own)));
            let fill = own_fill.or_else(|| given.fill(part, nth, all)).filter(|fill| fill.a >= 128)?;
            Some((fill, given.line(part, nth, all)))
        };
        let usual = |nth: usize| {
            let part = "node1";
            let accent = || self.theme.colors.get("accent1").copied();
            let fill = given.fill(part, nth, groups.len()).filter(|fill| fill.a >= 128).or_else(accent);
            (fill.unwrap_or(Rgba::rgb(0x44, 0x72, 0xC4)), given.line(part, nth, groups.len()))
        };
        let look = |(nth, group): (usize, &Vec<&PointWords>)| {
            let its = shape_of.get(group[0].id).and_then(|shapes| shapes.iter().find_map(filled));
            let (fill, line) = its.unwrap_or_else(|| usual(nth));
            let fill = over(fill, under);
            let line = over(line.unwrap_or(fill), under);
            // (A box no different from what it stands on is seen by its line.)
            let seen = |colour| contrast(colour, under) >= 1.2;
            (fill, if seen(fill) || seen(line) { line } else { letters_on(fill) })
        };
        groups.iter().enumerate().map(look).collect()
    }
}

/// The words of a box as a shape is written, to be read as one is.
fn words_of_box(group: &[&PointWords], alone: bool) -> String {
    let mut paragraphs = String::new();
    for point in group {
        let looks = match (point.depth <= 1, alone) {
            (true, true) => "algn=\"ctr\"><buNone/>",
            (true, false) => "algn=\"l\"><buNone/>",
            (false, _) => "algn=\"l\"><buChar/>",
        };
        for line in &point.lines {
            let line = line.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            let line = line.replace('\n', "</t></r><br/><r><t>");
            paragraphs += &format!("<p><pPr {looks}</pPr><r><t>{line}</t></r></p>");
        }
    }
    let anchor = if alone { "ctr" } else { "t" };
    format!("<sp><txBody><bodyPr anchor=\"{anchor}\"><normAutofit/></bodyPr>{paragraphs}</txBody></sp>")
}
