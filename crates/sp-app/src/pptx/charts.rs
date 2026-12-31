//! A chart, read from the numbers and names its own part keeps (never from the spreadsheet inside
//! the file) and drawn with a slide's own objects: bars as rectangles, axes, grid lines and series
//! as lines, and every word as a text box, so all of it can be changed on the slide.
//!
//! What a chart holds is counted before anything is made of it: one with more numbers than are
//! sensible as objects ([`MOST_POINTS`]) isn't drawn here, and neither is a kind this doesn't know.
//! Such a chart comes in as the picture the file keeps, or its slide is marked.

mod numbers;
mod outline;

use numbers::{Asked, Calendar, Scale, Unit, in_percent, shown};
use outline::{Path, Point, Step, between, on_circle, slice, straight, through};

use super::*;

/// The most numbers, and the most series, a chart is drawn from: each number is an object or two.
const MOST_POINTS: usize = 600;
const MOST_SERIES: usize = 64;
/// The most pieces of one chart's plot (bars, lines and pies laid over each other).
const MOST_GROUPS: usize = 8;
/// The most elements side by side anywhere in a chart's part, and in all of it. Each number is looked
/// up among its series' own, so a list of anything else would be gone through for every number.
const MOST_SIDE_BY_SIDE: usize = MOST_POINTS + 100;
const MOST_NODES: usize = 60_000;
/// How large the labels are tried, one after the other, until none runs into another.
const LABELS: [f64; 3] = [1.0, 0.85, 0.7];
/// How large a pie is tried, as a share of what it should be, and its labels, until they are on the chart and
/// none runs into another.
const PIES: [(f64, f64); 5] = [(1.0, 1.0), (0.85, 1.0), (0.75, 0.85), (0.65, 0.7), (0.5, 0.7)];
/// The most levels of names under one another.
const MOST_NAME_LEVELS: usize = 4;
/// Room between words and what they stand by, and the height of a line, as shares of their size.
const GAP: f64 = 0.4;
const LINE: f64 = 1.2;

#[derive(Clone, Copy, Debug, Default)]
struct Area {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Area {
    fn around((x, y): Point, w: f64, h: f64) -> Area {
        Area { x: x - w / 2.0, y: y - h / 2.0, w, h }
    }

    fn of(rect: SlideRect) -> Area {
        Area { x: f64::from(rect.x), y: f64::from(rect.y), w: f64::from(rect.w), h: f64::from(rect.h) }
    }

    /// The box around this one when it is turned about its middle, by so many degrees.
    fn turned(self, degrees: f64) -> Area {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let (sin, cos) = (sin.abs(), cos.abs());
        Area::around(self.middle(), self.w * cos + self.h * sin, self.w * sin + self.h * cos)
    }

    fn rect(self) -> SlideRect {
        SlideRect { x: self.x as f32, y: self.y as f32, w: self.w.max(1.0) as f32, h: self.h.max(1.0) as f32 }
    }

    fn middle(self) -> Point {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    fn right(self) -> f64 {
        self.x + self.w
    }

    fn bottom(self) -> f64 {
        self.y + self.h
    }

    fn meets(self, other: Area) -> bool {
        self.x < other.right() && other.x < self.right() && self.y < other.bottom() && other.y < self.bottom()
    }

    /// Never less than a tenth of `least`, so what is squeezed out still has a place.
    fn kept(self, least: Area) -> Area {
        Area { w: self.w.max(least.w / 10.0), h: self.h.max(least.h / 10.0), ..self }
    }
}

// ---- reading ---------------------------------------------------------------------------------

/// What an element with a yes or no says: yes when it says nothing else, `None` when it isn't there.
fn on(node: Node, name: &str) -> Option<bool> {
    child(node, name).map(|found| flag(found, "val").unwrap_or(true))
}

fn says<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(node, name)?.attribute("val")
}

fn number(node: Node, name: &str) -> Option<f64> {
    child(node, name).and_then(|found| num(found, "val")).filter(|v| v.is_finite() && v.abs() < 1e100)
}

/// A number the file may leave out, for `otherwise`. `None` when what it says is none of these.
fn in_range(node: Node, name: &str, most: std::ops::RangeInclusive<f64>, otherwise: f64) -> Option<f64> {
    if child(node, name).is_none() { Some(otherwise) } else { number(node, name).filter(|v| most.contains(v)) }
}

/// Whether a scale has this set to something that can't be read as a number.
fn unread_end(scaling: Option<Node>, name: &str) -> bool {
    scaling.is_some_and(|scaling| child(scaling, name).is_some() && number(scaling, name).is_none())
}

/// A place in a list, or nothing when it is no number.
fn place_of(node: Node) -> Option<usize> {
    node.attribute("idx")?.trim().parse().ok()
}

/// The numbers or names a series keeps, by their places.
#[derive(Default)]
struct Cache<'n> {
    /// How many there are, those left empty too; more than [`MOST_POINTS`] when it is too many.
    count: usize,
    points: Vec<(usize, &'n str, Option<&'n str>)>,
    code: &'n str,
    /// Names over the names: a year over its months.
    outer: Vec<Vec<(usize, &'n str, Option<&'n str>)>>,
    are_numbers: bool,
    /// Whether there is a list at all, even one with nothing in it.
    kept: bool,
    /// Whether a point of it is at a place the list doesn't have.
    astray: bool,
}

fn listed<'n>(list: Node<'n, '_>) -> Vec<(usize, &'n str, Option<&'n str>)> {
    children(list, "pt")
        .take(MOST_POINTS + 1)
        .filter_map(|pt| Some((place_of(pt)?, child(pt, "v")?.text().unwrap_or(""), pt.attribute("formatCode"))))
        .collect()
}

fn cache<'n>(holder: Option<Node<'n, '_>>) -> Cache<'n> {
    let mut found = Cache { code: "General", ..Cache::default() };
    let list = holder.into_iter().flat_map(|h| h.children()).find_map(|source| match source.tag_name().name() {
        "strRef" => child(source, "strCache"),
        "numRef" => child(source, "numCache"),
        "multiLvlStrRef" => child(source, "multiLvlStrCache"),
        "strLit" | "numLit" => Some(source),
        _ => None,
    });
    let Some(list) = list else { return found };
    found.kept = true;
    found.are_numbers = matches!(list.tag_name().name(), "numCache" | "numLit");
    if let Some(code) = child(list, "formatCode").and_then(|code| code.text()) {
        found.code = code;
    }
    if is(list, "multiLvlStrCache") {
        let mut levels = children(list, "lvl").take(MOST_NAME_LEVELS).map(listed);
        found.points = levels.next().unwrap_or_default();
        found.outer = levels.collect();
    } else {
        found.points = listed(list);
    }
    let most = MOST_POINTS + 1;
    found.count = match says(list, "ptCount").and_then(|count| count.trim().parse::<u64>().ok()) {
        Some(count) => usize::try_from(count).unwrap_or(most).min(most),
        None => found.points.iter().map(|(at, ..)| at.saturating_add(1).min(most)).max().unwrap_or(0),
    };
    let count = found.count;
    found.points.retain(|(at, ..)| *at < count);
    found.astray = children(list, "pt").take(MOST_POINTS + 1).any(|pt| place_of(pt).is_none_or(|at| at >= count));
    found
}

fn a_number(words: &str) -> Option<f64> {
    words.trim().parse::<f64>().ok().filter(|v| v.is_finite() && v.abs() < 1e100)
}

impl Cache<'_> {
    fn numbers(&self) -> Vec<Option<f64>> {
        let mut found = vec![None; self.count.min(MOST_POINTS)];
        for (at, words, _) in &self.points {
            if let Some(place) = found.get_mut(*at) {
                *place = a_number(words);
            }
        }
        found
    }

    /// Whether it says something that is no number: a number is missing then, and not an empty cell.
    /// `errors`: what a formula came to that couldn't be worked out (#N/A) counts too.
    fn unread(&self, errors: bool) -> bool {
        let odd = |words: &str| {
            let words = words.trim();
            !words.is_empty() && a_number(words).is_none() && (errors || !words.starts_with('#'))
        };
        self.astray || self.points.iter().any(|(_, words, _)| odd(words))
    }
}

/// Whether the numbers across of a series of points say something that is no number.
fn unread_across(ser: Node) -> bool {
    let across = cache(child(ser, "xVal"));
    across.are_numbers && across.unread(true)
}

/// Whether 3-D columns or bars say the same when they are drawn flat: boxes side by side or on each
/// other. Rows one behind the other would come out as neighbours, and a cone as a plain bar.
fn flattens(group: Node) -> bool {
    // (What the file leaves out is what the schema has as its default: "clustered", and "box".)
    let boxes = |of: Node| says(of, "shape").unwrap_or("box") == "box";
    matches!(says(group, "grouping").unwrap_or("clustered"), "clustered" | "stacked" | "percentStacked")
        && boxes(group)
        && children(group, "ser").all(boxes)
}

/// The series of a group in the order they are drawn in, which is that of its legend too.
fn in_order<'n, 'p>(group: Node<'n, 'p>) -> Vec<Node<'n, 'p>> {
    let mut all: Vec<Node> = children(group, "ser").take(MOST_SERIES + 1).collect();
    let last = all.len();
    all.sort_by_key(|ser| number(*ser, "order").filter(|v| *v >= 0.0).map_or(last, |v| v as usize));
    all
}

/// The names under the numbers of some groups: the longest list any series has, and of those as long
/// the first.
fn categories<'n, 'p: 'n>(groups: impl Iterator<Item = Node<'n, 'p>>) -> Cache<'n> {
    let mut most = Cache::default();
    for names in groups.flat_map(in_order).map(|ser| cache(child(ser, "cat"))) {
        if names.count > most.count {
            most = names;
        }
    }
    most
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Bars,
    Lines,
    Area,
    Scatter,
    Pie,
    Ring,
}

#[derive(Clone, Copy, PartialEq)]
enum Stack {
    None,
    On,
    /// Each of a stack as its share of the whole.
    Shares,
}

struct Series<'n, 'p> {
    node: Node<'n, 'p>,
    index: usize,
    order: usize,
    /// Its name in the file, and what it is called when it has none.
    name: String,
    named: bool,
    values: Vec<Option<f64>>,
    code: &'n str,
    codes: HashMap<usize, &'n str>,
    /// Across, for a chart of points, and how the file writes those.
    across: Vec<Option<f64>>,
    code_across: &'n str,
    /// What one number says of itself, and its label's.
    points: HashMap<usize, Node<'n, 'p>>,
    labels: HashMap<usize, Node<'n, 'p>>,
    /// Words for the labels, from other cells.
    cells: HashMap<usize, &'n str>,
}

struct Group<'n, 'p> {
    node: Node<'n, 'p>,
    kind: Kind,
    series: Vec<Series<'n, 'p>>,
    stack: Stack,
    /// Bars that lie down.
    lying: bool,
    /// Each number has a colour of its own.
    varied: bool,
    /// Its axes: the one its names (or its numbers across) are on, and the one its numbers are on.
    along: usize,
    up: usize,
    /// What its numbers, and those across, are counted in: thousands, say.
    unit: f64,
    unit_across: f64,
}

/// What an axis runs over.
enum Along {
    /// So many names, each in the middle of its room or, with `ends`, from end to end.
    Names {
        count: usize,
        ends: bool,
    },
    Numbers(Scale),
}

/// Where the numbers are on an axis of dates, each as far along as its date is.
struct Dates {
    unit: Unit,
    /// The first place on the axis.
    first: i64,
    /// The place of each number, from that one.
    places: Vec<f64>,
    /// The places with a date written at them.
    marks: Vec<f64>,
}

struct Axis<'n, 'p> {
    node: Option<Node<'n, 'p>>,
    id: &'n str,
    /// Left to right, not bottom to top.
    flat: bool,
    along: Along,
    turned: bool,
    gone: bool,
    look: Level,
    code: String,
    /// Where it crosses the other axis, from 0 to 1.
    crossing: f64,
    /// What is written along it: where, the words, and whether the file has them.
    labels: Vec<(f64, String, bool)>,
    fit: Fit,
    dates: Option<Dates>,
    /// What its numbers are counted in: thousands, say.
    unit: f64,
}

impl Axis<'_, '_> {
    /// Where a number, or the place of a name, is: from 0 at the left or the bottom to 1.
    fn at(&self, value: f64) -> f64 {
        let share = match self.along {
            Along::Names { count, ends: true } if count > 1 => value / (count - 1) as f64,
            Along::Names { count, .. } => (value + 0.5) / count.max(1) as f64,
            Along::Numbers(scale) => scale.at(value),
        };
        if self.turned { 1.0 - share } else { share }
    }

    /// The place of the number with this index: its own, or its date's.
    fn place(&self, at: usize) -> f64 {
        self.dates.as_ref().map_or(at as f64, |dates| dates.places.get(at).copied().unwrap_or(f64::NAN))
    }

    /// How far apart the words along it are, as a share of its length.
    fn apart(&self) -> f64 {
        match (&self.dates, &self.along) {
            (Some(dates), Along::Names { count, ends }) => {
                let pieces = if *ends { count.saturating_sub(1) } else { *count }.max(1) as f64;
                let least = dates.marks.windows(2).map(|two| two[1] - two[0]).fold(pieces, f64::min);
                least / pieces
            }
            _ => 1.0 / self.labels.len().max(1) as f64,
        }
    }

    fn within(&self, value: f64) -> f64 {
        self.at(value).clamp(0.0, 1.0)
    }

    /// Where another axis that says this crosses this one.
    fn crossed_by(&self, other: Option<Node>, calendar: Calendar) -> f64 {
        let value = other.and_then(|node| number(node, "crossesAt"));
        let value = match &self.dates {
            Some(dates) => {
                value.and_then(|v| calendar.place(v, dates.unit)).map(|at| (at.saturating_sub(dates.first) + 1) as f64)
            }
            None => value,
        };
        let end = |last: bool| if last != self.turned { 1.0 } else { 0.0 };
        match (value, other.and_then(|node| says(node, "crosses")), &self.along) {
            (Some(value), _, Along::Numbers(_)) => self.within(value),
            (Some(value), _, Along::Names { count, ends }) => {
                // It goes before the name of that place, or through it where they run from end to end.
                let pieces = if *ends { count.saturating_sub(1) } else { *count };
                let share = ((value - 1.0) / pieces.max(1) as f64).clamp(0.0, 1.0);
                if self.turned { 1.0 - share } else { share }
            }
            (None, Some("max"), _) => end(true),
            (None, Some("min"), _) | (None, _, Along::Names { .. }) => end(false),
            (None, _, Along::Numbers(scale)) => self.within(0.0_f64.clamp(scale.min, scale.max)),
        }
    }

    fn label_place(&self) -> &str {
        self.node.and_then(|node| says(node, "tickLblPos")).unwrap_or("nextTo")
    }

    /// Whether its words are at the far side (the top or the right).
    fn far(&self) -> bool {
        match self.label_place() {
            "high" => true,
            "low" => false,
            _ => self.crossing > 0.99,
        }
    }
}

/// How the words along an axis fit: turned by degrees, how large, every how many of them, and how
/// much room they take away from the plot.
#[derive(Clone, Copy, Default)]
struct Fit {
    turn: f64,
    size: f64,
    every: usize,
    thick: f64,
    /// The most lines a turned name is broken into.
    lines: usize,
}

/// Where the file puts a part of the chart, in shares of the whole.
struct Manual {
    inner: bool,
    x: Option<f64>,
    y: Option<f64>,
    w: Option<f64>,
    h: Option<f64>,
    /// From the chart's corner, not from where it would be; and the right and bottom, not the size.
    edges: [bool; 4],
}

fn manual(of: Node) -> Option<Manual> {
    let layout = child(child(of, "layout")?, "manualLayout")?;
    let share = |name| number(layout, name).filter(|v| v.abs() <= 2.0);
    let edge = |name| says(layout, name) == Some("edge");
    let found = Manual {
        inner: says(layout, "layoutTarget") == Some("inner"),
        x: share("x"),
        y: share("y"),
        w: share("w"),
        h: share("h"),
        edges: [edge("xMode"), edge("yMode"), edge("wMode"), edge("hMode")],
    };
    (found.x.is_some() || found.y.is_some()).then_some(found)
}

impl Manual {
    fn over(&self, own: Area, space: Area) -> Area {
        let start = |said: Option<f64>, edge: bool, own: f64, from: f64, long: f64| match said {
            Some(share) if edge => from + share * long,
            Some(share) => own + share * long,
            None => own,
        };
        let x = start(self.x, self.edges[0], own.x, space.x, space.w);
        let y = start(self.y, self.edges[1], own.y, space.y, space.h);
        let size = |said: Option<f64>, edge: bool, own: f64, before: f64, long: f64| match said {
            Some(share) if edge => share * long - before,
            Some(share) => share * long,
            None => own,
        };
        let w = size(self.w, self.edges[2], own.w, x - space.x, space.w);
        let h = size(self.h, self.edges[3], own.h, y - space.y, space.h);
        Area { x, y, w: if w > 0.0 { w } else { own.w }, h: if h > 0.0 { h } else { own.h } }
    }
}

/// The words of a rich text that the file has itself, not those that stand for a number.
fn own_words(rich: Node, letters: &mut Letters, times: i64) {
    for run in rich.descendants().filter(|n| is(*n, "t") && n.parent().is_none_or(|p| !stands_for(p))) {
        count_letters(run.text().unwrap_or(""), times, letters);
    }
}

/// A field in a label, which stands for the number, the name or a cell.
fn stands_for(node: Node) -> bool {
    const KINDS: [&str; 7] = ["VALUE", "YVALUE", "XVALUE", "CATEGORYNAME", "SERIESNAME", "PERCENTAGE", "CELLRANGE"];
    is(node, "fld") && node.attribute("type").is_some_and(|kind| KINDS.contains(&kind))
}

const SHOWS: [&str; 4] = ["showVal", "showCatName", "showSerName", "showPercent"];

/// Whether a label shows a cell whose words the file doesn't keep where they can be read.
fn unsaid(label: Node) -> bool {
    let Some(tx) = child(label, "tx").filter(|_| on(label, "delete") != Some(true)) else { return false };
    let of_cell = |n: Node| is(n, "fld") && n.attribute("type") == Some("CELLREF");
    let stand_in = |n: Node| children(n, "t").any(|t| t.text().is_some_and(|words| words.starts_with('[')));
    match child(tx, "rich") {
        Some(rich) => rich.descendants().any(|n| of_cell(n) && stand_in(n)),
        None => !cache(Some(tx)).kept,
    }
}

fn shows_something(label: Node) -> bool {
    on(label, "delete") != Some(true) && SHOWS.iter().any(|name| on(label, name) == Some(true))
}

/// Which names somebody took out of a legend, by their place in it.
fn left_out(legend: Node) -> HashSet<usize> {
    children(legend, "legendEntry")
        .filter(|entry| on(*entry, "delete") == Some(true))
        .filter_map(|entry| says(entry, "idx")?.trim().parse().ok())
        .collect()
}

/// The letters of the words a chart shows, counted in its part apart from the drawing: its titles,
/// and the names in its legend and along its axes.
fn shown_words(space: Node, drawn_on: Option<Node>) -> Letters {
    let mut letters = Letters::new();
    let words_in = |title: Option<Node>, letters: &mut Letters| {
        let Some(tx) = title.and_then(|title| child(title, "tx")) else { return };
        if let Some(rich) = child(tx, "rich") {
            count_words(rich, 1, letters);
        }
        cache(Some(tx)).points.iter().for_each(|(_, words, _)| count_letters(words, 1, letters));
    };
    let Some(chart) = child(space, "chart") else { return letters };
    let Some(plot) = child(chart, "plotArea") else { return letters };
    words_in(child(chart, "title"), &mut letters);
    let gone = |axis: Node| on(axis, "delete") == Some(true);
    for axis in plot.children().filter(|n| n.tag_name().name().ends_with("Ax") && !gone(*n)) {
        words_in(child(axis, "title"), &mut letters);
        words_in(child(axis, "dispUnits").and_then(|units| child(units, "dispUnitsLbl")), &mut letters);
    }
    let groups: Vec<Node> =
        plot.children().filter(|n| n.tag_name().name().ends_with("Chart")).take(MOST_GROUPS).collect();
    let round = |group: Node| {
        let kind = group.tag_name().name();
        kind.contains("pie") || kind.contains("doughnut") || kind.contains("Pie")
    };
    let names_of = |groups: &[Node], shown: &dyn Fn(usize) -> bool, letters: &mut Letters| {
        let most = categories(groups.iter().copied());
        if most.are_numbers {
            return;
        }
        for (_, words, _) in most.points.iter().filter(|(at, ..)| shown(*at)).chain(most.outer.iter().flatten()) {
            count_letters(words, 1, letters);
        }
    };
    if let Some(legend) = child(chart, "legend") {
        let out = left_out(legend);
        let count: usize = groups.iter().map(|group| children(*group, "ser").count()).sum();
        let mut start = 0;
        for group in &groups {
            let varied = on(*group, "varyColors").unwrap_or(round(*group));
            if varied && (round(*group) || count == 1) {
                names_of(&[*group], &|at| !out.contains(&(start + at)), &mut letters);
                start += categories(std::iter::once(*group)).count;
                continue;
            }
            for ser in in_order(*group).into_iter().take(MOST_SERIES) {
                if !out.contains(&start) {
                    words_in(Some(ser), &mut letters);
                }
                start += 1;
            }
        }
    }
    let named = |n: &Node| matches!(n.tag_name().name(), "catAx" | "dateAx") && !gone(*n);
    for axis in plot.children().filter(named).take(MOST_GROUPS) {
        if says(axis, "tickLblPos") == Some("none") {
            continue;
        }
        let skip = number(axis, "tickLblSkip").filter(|n| *n >= 1.0).map_or(1, |n| n as usize);
        let id = says(axis, "axId").unwrap_or("");
        let on_it = |group: &Node| children(*group, "axId").any(|own| own.attribute("val") == Some(id));
        let on_it: Vec<Node> = groups.iter().copied().filter(on_it).collect();
        names_of(&on_it, &|at| at.is_multiple_of(skip), &mut letters);
    }
    if let Some(drawn_on) = drawn_on {
        count_words(drawn_on, 1, &mut letters);
    }
    letters
}

/// The letters of the words typed in a label, or kept of the cell it is linked to.
fn typed_words(label: Node, letters: &mut Letters) {
    let Some(tx) = child(label, "tx") else { return };
    match child(tx, "rich") {
        Some(rich) => own_words(rich, letters, 1),
        None => cache(Some(tx)).points.iter().for_each(|(_, words, _)| count_letters(words, 1, letters)),
    }
}

// ---- drawing ---------------------------------------------------------------------------------

/// What something is filled and lined with.
#[derive(Clone, Default)]
struct Paint {
    fill: Option<Fill>,
    stroke: Option<StrokeLook>,
    /// How that line is dashed and ended.
    look: sp_model::LineLook,
}

/// A line's colour and width, and how it is dashed and ended.
#[derive(Clone, PartialEq)]
struct Pen {
    stroke: StrokeLook,
    look: sp_model::LineLook,
}

impl Pen {
    fn plain(stroke: StrokeLook) -> Pen {
        Pen { stroke, look: sp_model::LineLook::default() }
    }

    fn paint(self) -> Paint {
        Paint { fill: None, stroke: Some(self.stroke), look: self.look }
    }
}

impl Paint {
    fn visible(&self) -> bool {
        self.stroke.is_some() || !matches!(self.fill, None | Some(Fill::None))
    }
}

/// A piece of the drawing, from the back to the front.
enum Item {
    /// And whether its shadow falls the same way however it is turned.
    Object(Box<Object>, bool),
    /// An outline of its own form, with its name.
    Path(String, Path, Box<Paint>),
}

/// The words to put somewhere.
enum Said<'n, 'p> {
    /// An element with a rich text in it (`c:tx`).
    Rich(Node<'n, 'p>),
    /// Words of the file, or made here: a number along an axis.
    Plain(String),
}

/// How words stand in their place.
#[derive(Clone, Copy)]
struct Stand {
    align: Align,
    valign: VAlign,
    /// Degrees, clockwise.
    turn: f64,
    /// Made smaller when they don't fit.
    fit: bool,
    /// Not words the file has, but made from its numbers.
    made: bool,
}

const MIDDLE: Stand = Stand { align: Align::Center, valign: VAlign::Middle, turn: 0.0, fit: false, made: false };

struct Marker<'n> {
    symbol: &'n str,
    /// In slide units.
    size: f64,
    paint: Paint,
}

/// What a legend shows beside a name.
struct Key<'n> {
    name: String,
    made: bool,
    paint: Option<Paint>,
    line: Option<Pen>,
    marker: Option<Marker<'n>>,
}

/// About how wide words are, in shares of their size: the reader has no typefaces to ask, so boxes
/// have some room to spare.
fn ems(words: &str) -> f64 {
    let wide = |c: char| match c {
        'i' | 'l' | 'j' | '.' | ',' | ':' | ';' | '\'' | '|' | '!' | 'I' | '(' | ')' | '[' | ']' | ' ' => 0.29,
        'f' | 't' | 'r' | '-' | '/' | '"' => 0.37,
        'm' | 'w' | 'M' | 'W' | '%' | '@' | 'ш' | 'щ' | 'ж' | 'ю' | 'Ш' | 'Щ' | 'Ж' | 'Ю' | 'м' | 'М' => 0.88,
        c if c.is_ascii_lowercase() || c.is_ascii_digit() => 0.53,
        c if c.is_uppercase() => 0.67,
        c if u32::from(c) >= 0x1100 => 1.0,
        _ => 0.56,
    };
    words.chars().map(wide).sum()
}

/// The same in Calibri, the typeface most files name, whose letters are a fifth narrower than those
/// of others. (The plot's place follows from these, on whatever computer it is reckoned.)
fn ems_of_calibri(words: &str) -> f64 {
    let wide = |c: char| match c {
        'i' | 'j' | 'l' | 'I' | ' ' | '.' | ',' | ':' | ';' | '\'' | '|' | '!' => 0.24,
        'f' | 't' | 'r' | '-' | '(' | ')' | '[' | ']' => 0.32,
        'c' | 's' | 'z' | 'J' | 'v' | 'x' | 'y' | 'k' | '/' | '"' => 0.42,
        'm' | 'w' | 'M' | 'W' | '%' | '@' => 0.79,
        'E' | 'F' | 'L' | 'S' | 'T' | 'Y' => 0.48,
        'N' | 'O' | 'Q' | 'D' | 'H' | 'U' | 'G' => 0.64,
        c if c.is_ascii_alphanumeric() => 0.51,
        _ => ems(c.encode_utf8(&mut [0; 4])) * 0.93,
    };
    words.chars().map(wide).sum()
}

/// The size of a look's letters in points, whatever the file says.
fn points(look: &Level) -> f64 {
    look.size.filter(|size| size.is_finite()).unwrap_or(10.0).clamp(1.0, 400.0)
}

/// The widest line of words broken to fit `room`, and how many lines there are.
fn broken(words: &str, room: f64, size: f64) -> (f64, usize) {
    let (mut widest, mut count) = (0.0_f64, 0);
    for line in words.split('\n') {
        let mut long = 0.0;
        count += 1;
        for word in line.split_whitespace() {
            let wide = ems(word) * size;
            if long > 0.0 && long + 0.29 * size + wide > room {
                count += 1;
                long = 0.0;
            }
            long += wide + if long > 0.0 { 0.29 * size } else { 0.0 };
            widest = widest.max(long);
        }
    }
    (widest, count)
}

/// How long the box of turned words so wide is, with a little room for another typeface.
fn turned_long(wide: f64, size: f64) -> f64 {
    wide * 1.12 + size * 0.3
}

/// How the words along an axis of dates may be apart: the first of these with which they fit.
const APART: [(Unit, i64); 16] = [
    (Unit::Days, 1),
    (Unit::Days, 2),
    (Unit::Days, 7),
    (Unit::Days, 14),
    (Unit::Months, 1),
    (Unit::Months, 2),
    (Unit::Months, 3),
    (Unit::Months, 6),
    (Unit::Years, 1),
    (Unit::Years, 2),
    (Unit::Years, 5),
    (Unit::Years, 10),
    (Unit::Years, 50),
    (Unit::Years, 100),
    (Unit::Years, 1_000),
    (Unit::Years, 10_000),
];

struct Plot<'x, 'b, 'p> {
    cx: SlideCx<'b, 'p>,
    rels: &'x Rels,
    space: Area,
    /// Slide units in a point.
    unit: f64,
    /// The look all the chart's words start from.
    base: Level,
    calendar: Calendar,
    style: usize,
    /// How many series the colours are shared out over.
    many: usize,
    items: Vec<Item>,
    /// The letters of words made here, less those of names left out for want of room.
    made: Letters,
    /// The file has a picture of the chart, to be taken where this can't draw all of it.
    pictured: bool,
    /// What the file says of a number that isn't there: it leaves a gap, is nothing, or is passed over.
    blanks: String,
    /// Where the labels' words are, and whether some of them run into each other.
    labelled: Vec<Area>,
    crowded: bool,
    /// Whether a label had to be moved to stay on the chart.
    outside: bool,
    /// Whether one was moved along the edge of a pie to be read.
    slid: bool,
    /// How much smaller the labels are than the file says, so that they don't.
    less: f64,
    /// The labels of their own that numbers on the plot have (one can stay in the file after its
    /// number is gone), and whether one of them says what the file doesn't keep.
    own_labels: HashSet<NodeId>,
    unsaid: bool,
    /// Where the plot is, when the file doesn't say all of that.
    own_plot: Option<Area>,
    /// Whether the file has no place at all for the plot, so that it is laid out by `own`.
    free_plot: bool,
    /// The room there is for one with the words along its axes.
    free: Area,
}

/// Where the plot is when the file leaves it to the program, as measured in pictures of charts that
/// PowerPoint drew: at each side so many points, and words with room beside them in shares of
/// their size.
mod own {
    pub const LEFT: f64 = 5.0;
    pub const RIGHT: f64 = 11.0;
    /// Between the chart's edge and its legend, and the legend and the plot.
    pub const LEGEND: (f64, f64) = (4.5, 6.5);
    pub const TOP: f64 = 14.0;
    pub const BOTTOM: f64 = 6.0;
    /// A line, and how much of one the numbers beside the plot stick out over its top.
    pub const LINE: f64 = 1.22;
    pub const OVER: f64 = 0.61;
    /// Between an axis and the words beside it, and beyond those.
    pub const BESIDE: (f64, f64) = (0.9, 0.1);
    pub const UNDER: f64 = 0.66;
    /// What a name in a legend takes besides its letters, and a legend under the plot besides its lines.
    pub const KEY: f64 = 2.4;
    pub const LEGEND_UNDER: f64 = 1.03;
    /// Round a pie or a ring, over a title besides its lines, and beside a legend besides its words and
    /// their keys, each of which takes so much there.
    pub const ROUND: f64 = 10.7;
    pub const ROUND_TITLE: f64 = 9.25;
    pub const ROUND_LEGEND: f64 = 15.5;
    pub const ROUND_KEY: f64 = 0.78;
    /// How large one is, as a share of its room, when labels may be beside it.
    pub const LABELLED: f64 = 0.866;
}

/// An outline as objects of the slide. An open line comes in as straight pieces with round ends, one
/// that closes (a pie's slice) as one object with its fill and its edge. `None` for one that can't be
/// drawn as the file says.
fn outlined(name: &str, path: &Path, paint: &Paint, pieces: usize) -> Option<Vec<Object>> {
    if closed(path) {
        return enclosed(name, path, paint).map(|object| vec![object]);
    }
    let Some(stroke) = paint.stroke else { return Some(Vec::new()) };
    if paint.look != sp_model::LineLook::default() {
        return dashed(name, path, stroke, &paint.look).map(|object| vec![object]);
    }
    Some(straight(path, pieces).into_iter().map(|(from, to)| line_object(name, from, to, stroke, true)).collect())
}

fn closed(path: &Path) -> bool {
    path.0.contains(&Step::Close)
}

fn enclosed(name: &str, path: &Path, paint: &Paint) -> Option<Object> {
    // (Its fill is the object's own, so that one can be chosen for a slice that has none too.)
    let mut object = formed(name, path, sp_model::PathFill::Own, &paint.look)?;
    match &paint.fill {
        None | Some(Fill::None) => {}
        Some(Fill::Solid(colour)) => object.fill = Some(*colour),
        Some(Fill::Gradient(from, gradient)) => (object.fill, object.gradient) = (Some(*from), Some(gradient.clone())),
        // (An object with an outline has no picture in it.)
        Some(Fill::Picture(..)) => return None,
    }
    object.stroke = paint.stroke;
    Some(object)
}

/// A line that is dashed, or has arrowheads, is one object, so that the dashes run on round its
/// corners.
fn dashed(name: &str, path: &Path, stroke: StrokeLook, look: &sp_model::LineLook) -> Option<Object> {
    let mut object = if let [Step::Move(from), Step::Line(to)] = path.0[..] {
        // A straight one lies in a box of no height, turned.
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let long = dx.hypot(dy);
        let (x, y) = ((from.0 + to.0 - long) / 2.0, (from.1 + to.1) / 2.0);
        let mut object = base_object(name, SlideRect { x: x as f32, y: y as f32, w: long as f32, h: 0.0 });
        object.rotation = dy.atan2(dx).to_degrees() as f32;
        let steps = vec![sp_model::OutlineStep::Move([0.0, 0.0]), sp_model::OutlineStep::Line([1.0, 0.0])];
        object.outline = Some(one_path(steps, sp_model::PathFill::None, look)?);
        object
    } else {
        formed(name, path, sp_model::PathFill::None, look)?
    };
    object.stroke = Some(stroke);
    Some(object)
}

/// An object with this outline, in the box that is around it.
fn formed(name: &str, path: &Path, fill: sp_model::PathFill, look: &sp_model::LineLook) -> Option<Object> {
    use sp_model::OutlineStep;
    let (mut from, mut to) = ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY));
    for (x, y) in straight(path, 16).into_iter().flat_map(|(start, end)| [start, end]) {
        (from, to) = ((from.0.min(x), from.1.min(y)), (to.0.max(x), to.1.max(y)));
    }
    let area = Area { x: from.0, y: from.1, w: (to.0 - from.0).max(1.0), h: (to.1 - from.1).max(1.0) };
    if ![area.x, area.y, area.w, area.h].iter().all(|v| v.is_finite()) {
        return None;
    }
    let share = |(x, y): Point| [((x - area.x) / area.w) as f32, ((y - area.y) / area.h) as f32];
    let steps = path.0.iter().map(|step| match *step {
        Step::Move(to) => OutlineStep::Move(share(to)),
        Step::Line(to) => OutlineStep::Line(share(to)),
        Step::Curve(first, second, to) => OutlineStep::Curve(share(first), share(second), share(to)),
        Step::Close => OutlineStep::Close,
    });
    let mut object = base_object(name, area.rect());
    object.outline = Some(one_path(steps.collect(), fill, look)?);
    Some(object)
}

fn one_path(
    steps: Vec<sp_model::OutlineStep>,
    fill: sp_model::PathFill,
    look: &sp_model::LineLook,
) -> Option<sp_model::Outline> {
    let path = sp_model::OutlinePath { steps, fill, line: true };
    Some(sp_model::Outline::new(vec![path])?.with_look(look.clone()))
}

/// The outline of a shape, a rectangle's too, for an edge that is dashed.
fn edged(shape: Shape) -> Option<sp_model::Outline> {
    use sp_model::OutlineStep::{Close, Line, Move};
    crate::pptx_outline::of_shape(shape).or_else(|| {
        let steps = vec![Move([0.0, 0.0]), Line([1.0, 0.0]), Line([1.0, 1.0]), Line([0.0, 1.0]), Close];
        sp_model::Outline::new(vec![sp_model::OutlinePath { steps, fill: sp_model::PathFill::Own, line: true }])
    })
}

/// A straight line: a thin box, turned, with round ends when it is one of several that join.
fn line_object(name: &str, from: Point, to: Point, stroke: StrokeLook, round: bool) -> Object {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let wide = f64::from(stroke.width);
    let middle = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
    let long = dx.hypot(dy) + if round { wide } else { 0.0 };
    let upright = !round && dx.abs() < 1e-6;
    let area = if upright { Area::around(middle, wide, long) } else { Area::around(middle, long, wide) };
    let mut object = base_object(name, area.rect());
    object.fill = Some(stroke.color);
    if !upright {
        object.rotation = dy.atan2(dx).to_degrees() as f32;
    }
    if round {
        object.kind = ObjectKind::Shape { shape: Shape::RoundedRect, corner: Some(Shape::CORNER_MOST) };
    }
    object
}

impl<'n, 'p: 'n> Plot<'_, '_, 'p> {
    fn scheme(&self, name: &str) -> Option<Rgba> {
        let name = self.cx.map.get(name).map_or(name, String::as_str);
        self.cx.theme.colors.get(name).copied()
    }

    fn dark(&self) -> Rgba {
        self.scheme("tx1").or_else(|| self.scheme("dk1")).unwrap_or(Rgba::BLACK)
    }

    /// The grey of lines that say no colour: between the words' colour and the background's.
    fn faint(&self) -> Rgba {
        let (dark, light) = (self.dark(), self.scheme("bg1").or_else(|| self.scheme("lt1")).unwrap_or(Rgba::WHITE));
        let mix = |a: u8, b: u8| (f64::from(a) * 0.475 + f64::from(b) * 0.525).round() as u8;
        Rgba::rgb(mix(dark.r, light.r), mix(dark.g, light.g), mix(dark.b, light.b))
    }

    /// The colour of the series (or number) in this place, of so many, when it says none: the
    /// theme's six in turn, then darker and lighter ones of the same; or, in the styles of one
    /// colour, that one from dark to light.
    fn colour(&self, at: usize, of: usize) -> Rgba {
        /// What becomes of the lightness each time round: times, and plus.
        const ROUNDS: [(f64, f64); 9] = [
            (1.0, 0.0),
            (0.6, 0.0),
            (0.8, 0.2),
            (0.8, 0.0),
            (0.6, 0.4),
            (0.5, 0.0),
            (0.7, 0.3),
            (0.7, 0.0),
            (0.5, 0.5),
        ];
        let accent = |n: usize| self.scheme(&format!("accent{n}")).unwrap_or(Rgba::rgb(127, 127, 127));
        let changed = |colour: Rgba, times: f64, plus: f64| {
            let (h, s, l) = to_hsl(colour);
            from_hsl(h, s, (l * times + plus).clamp(0.0, 1.0), colour.a)
        };
        let share = (at % of.max(1) + 1) as f64 / (of.max(1) + 1) as f64;
        let from_dark = |colour: Rgba| {
            if share < 0.5 { changed(colour, 0.5 + share, 0.0) } else { changed(colour, 1.5 - share, share - 0.5) }
        };
        match self.style.saturating_sub(1) % 8 {
            0 => from_dark(Rgba::rgb(127, 127, 127)),
            1 => {
                let (times, plus) = ROUNDS[at / 6 % ROUNDS.len()];
                changed(accent(at % 6 + 1), times, plus)
            }
            one => from_dark(accent(one - 1)),
        }
    }

    /// A look put on another: what the first paragraph of a part's `txPr` says.
    fn look(&self, of: Option<Node>, from: &Level) -> Level {
        let mut look = from.clone();
        let said = of
            .and_then(|of| child(of, "txPr"))
            .and_then(|body| child(body, "p"))
            .and_then(|paragraph| child(paragraph, "pPr"));
        if let Some(said) = said {
            look.overlay_paragraph(said, &self.cx.colours(), self.cx.theme);
        }
        look
    }

    /// How the file turns the words of a part, in degrees, if it says.
    fn turn(of: Node) -> Option<f64> {
        let rich = child(of, "tx").and_then(|tx| child(tx, "rich"));
        let body = child(rich.or_else(|| child(of, "txPr"))?, "bodyPr")?;
        match body.attribute("vert") {
            Some("vert270") => return Some(-90.0),
            Some("vert") => return Some(90.0),
            _ => {}
        }
        let turn = body.attribute("rot")?.trim().parse::<f64>().ok()? / 60_000.0;
        // (A thousand degrees stand for "as it fits".)
        (turn.abs() <= 90.0).then_some(turn)
    }

    fn size(&self, look: &Level) -> f64 {
        points(look) * self.unit * if look.bold == Some(true) { 1.05 } else { 1.0 }
    }

    fn line_height(&self, look: &Level) -> f64 {
        points(look) * self.unit * LINE
    }

    /// How wide and high words are in a room so wide.
    fn measured(&self, said: &Said, look: &Level, room: f64) -> (f64, f64) {
        match said {
            Said::Plain(words) => {
                let (wide, lines) = broken(words, room, self.size(look));
                (wide, lines as f64 * self.line_height(look))
            }
            Said::Rich(tx) => {
                let (mut wide, mut high) = (0.0_f64, 0.0);
                for paragraph in child(*tx, "rich").into_iter().flat_map(|rich| children(rich, "p")) {
                    let mut look = look.clone();
                    if let Some(said) = child(paragraph, "pPr").and_then(|p| child(p, "defRPr")) {
                        look.size = num(said, "sz").map(|sz| sz / 100.0).or(look.size);
                    }
                    let largest = paragraph_parts(paragraph)
                        .into_iter()
                        .filter_map(|run| child(run, "rPr").and_then(|r| num(r, "sz")))
                        .fold(None, |most: Option<f64>, sz| Some(most.map_or(sz, |most| most.max(sz))));
                    look.size = largest.map(|sz| sz / 100.0).or(look.size);
                    let (w, lines) = broken(&paragraph_words(paragraph), room, self.size(&look));
                    wide = wide.max(w);
                    high += lines as f64 * self.line_height(&look);
                }
                (wide, high)
            }
        }
    }

    /// Puts words in a place, read by the reader of a slide's own.
    fn say(&mut self, name: String, said: &Said, look: &Level, area: Area, stand: Stand) {
        let none = Rels::new();
        let parts = Parts { rels: &none, default_style: None, master_styles: None, layout: None, master: None };
        self.cx.words_from = Some(Level { align: Some(stand.align), ..look.clone() });
        let object = match said {
            Said::Rich(tx) => self.cx.text(&[*tx], None, &parts, area.rect()),
            Said::Plain(words) => {
                let words = words.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
                let words = words.replace('\n', "</t></r><br/><r><t>");
                let tx = format!("<tx><rich><p><r><t>{words}</t></r></p></rich></tx>");
                parse(&tx).and_then(|tx| self.cx.text(&[tx.root_element()], None, &parts, area.rect()))
            }
        };
        self.cx.words_from = None;
        let Some(Words { mut object, still, .. }) = object else { return };
        object.name = name;
        object.rotation = stand.turn as f32;
        if let ObjectKind::Text { text, style, .. } = &mut object.kind {
            style.margins = Some([0.0; 4]);
            style.valign = Some(stand.valign);
            style.scaling = Some(if stand.fit { Scaling::TextDown } else { Scaling::None });
            if stand.made {
                count_letters(text, 1, &mut self.made);
            }
        }
        self.items.push(Item::Object(Box::new(object), still));
    }

    fn rectangle(&mut self, name: &str, area: Area, paint: &Paint) {
        self.shape(name, area, paint, Shape::Rectangle);
    }

    fn shape(&mut self, name: &str, area: Area, paint: &Paint, shape: Shape) {
        if !paint.visible() {
            return;
        }
        let mut object = match &paint.fill {
            Some(Fill::Picture(id, shown)) => {
                let path = self.rels.get(id).map(|(_, path)| path.clone());
                match path.and_then(|path| self.cx.picture_object(name, area.rect(), &path, *shown)) {
                    Some(object) => object,
                    None => return self.cx.flag(t("notices.pptx.picture_unread", "a picture couldn't be read")),
                }
            }
            other => {
                let mut object = base_object(name, area.rect());
                object.kind = ObjectKind::Shape { shape, corner: None };
                match other {
                    Some(Fill::Solid(colour)) => object.fill = Some(*colour),
                    Some(Fill::Gradient(from, gradient)) => {
                        (object.fill, object.gradient) = (Some(*from), Some(gradient.clone()));
                    }
                    _ => {}
                }
                object
            }
        };
        object.stroke = paint.stroke;
        if !paint.look.dashes.is_empty() && object.stroke.is_some() && !matches!(paint.fill, Some(Fill::Picture(..))) {
            object.outline = edged(shape).map(|form| form.with_look(paint.look.clone()));
        }
        self.items.push(Item::Object(Box::new(object), false));
    }

    fn line(&mut self, name: &str, from: Point, to: Point, pen: &Pen) {
        if pen.look != sp_model::LineLook::default() {
            let path = through(&[from, to], false);
            return self.items.push(Item::Path(name.to_owned(), path, Box::new(pen.clone().paint())));
        }
        let stroke = pen.stroke;
        self.items.push(Item::Object(Box::new(line_object(name, from, to, stroke, false)), false));
    }

    /// The box behind a part of the chart, if the file paints one.
    fn boxed(&mut self, name: &str, of: Node, area: Area) {
        let look = self.cx.look(&[of], false);
        let line = self.cx.line_look(&[of], look.stroke.as_ref());
        self.rectangle(name, area, &Paint { fill: look.fill, stroke: look.stroke, look: line });
    }

    /// What a bar or a slice is painted with: its own, its series', or the colour of its place.
    fn paint(&self, chain: &[Node], own: Rgba) -> Paint {
        let look = self.cx.look(chain, false);
        let line = self.cx.line_look(chain, look.stroke.as_ref());
        Paint { fill: Some(look.fill.unwrap_or(Fill::Solid(own))), stroke: look.stroke, look: line }
    }

    /// The line of a part, if it shows: the colour and width it says, else these.
    fn stroke(&self, chain: &[Node], own: Rgba, points: f64) -> Option<Pen> {
        let width = (points * self.unit).max(1.0) as f32;
        let said = chain.iter().filter_map(|n| child(*n, "spPr")).find_map(|p| child(p, "ln"));
        let Some(said) = said else { return Some(Pen::plain(StrokeLook { width, color: own })) };
        let wide = num(said, "w").map(|w| self.cx.geometry.units(w).max(1.0));
        let look = self.cx.look(chain, false).stroke;
        if look.is_none() && child(said, "noFill").is_some() {
            return None;
        }
        let stroke = StrokeLook { width: wide.unwrap_or(width), color: look.map_or(own, |look| look.color) };
        Some(Pen { look: self.cx.line_look(chain, Some(&stroke)), stroke })
    }

    fn named(parts: &[&str]) -> String {
        let words = std::iter::once("Chart").chain(parts.iter().copied().filter(|part| !part.is_empty()));
        let name = words.collect::<Vec<_>>().join(", ").replace('\n', " ");
        name.chars().take(LONGEST_NAME).collect()
    }

    // ---- the whole ---------------------------------------------------------------------------

    /// Lays the chart out. `None` for one that can't be drawn: of a kind not known, with nothing in
    /// it, or with more in it than is sensible.
    fn lay_out(&mut self, root: Node<'n, 'p>) -> Option<()> {
        let chart = child(root, "chart")?;
        let area = child(chart, "plotArea")?;
        let mut axes = self.axes(area);
        let groups = self.groups(area, &mut axes)?;
        // A chart is drawn with all it has or not at all.
        let extra = |name: &str| {
            matches!(name, "trendline" | "errBars" | "hiLowLines" | "upDownBars" | "dropLines" | "serLines")
        };
        let mut drawn =
            groups.iter().flat_map(|g| g.node.children().chain(g.series.iter().flat_map(|s| s.node.children())));
        if drawn.any(|n| extra(n.tag_name().name())) || child(area, "dTable").is_some() {
            return None;
        }
        self.boxed("Chart background", root, self.space);
        let margin = self.space.w.min(self.space.h) * 0.025;
        let mut room = Area {
            x: self.space.x + margin,
            y: self.space.y + margin,
            w: self.space.w - 2.0 * margin,
            h: self.space.h - 2.0 * margin,
        };
        let whole = room;
        let title = self.title(chart, &groups, &mut room);
        let titled = room;
        let mut legend = child(chart, "legend").map(|legend| self.legend(legend, &groups, &mut room));
        let round = groups.iter().any(|group| matches!(group.kind, Kind::Pie | Kind::Ring));
        let (high, rooms) = (title.as_ref().map(|title| title.2.h), [whole, titled, room]);
        self.free = if round {
            self.free_round(chart, high, legend.as_ref(), [titled, room])
        } else {
            self.left_free(chart, high, legend.as_ref(), rooms)
        };
        // Under a plot the file has a place for, a legend without one stands in the room that leaves.
        if let Some((node, _, words, _)) = &mut legend
            && says(*node, "legendPos") == Some("b")
            && manual(*node).is_none()
            && let Some(plot) = manual(area).map(|place| place.over(room, self.space))
        {
            let under = self.space.bottom() - plot.bottom();
            if words.y < plot.bottom() && words.h <= under {
                words.y = plot.bottom() + (under - words.h) / 2.0;
            }
        }
        if round {
            // (A legend somebody moved may be where a label would be.)
            let taken = legend.as_ref().filter(|(node, ..)| manual(*node).is_some()).map(|legend| legend.2);
            self.pies(area, &groups, room, taken)?;
        } else {
            self.plot(area, &groups, &mut axes, room)?;
        }
        // (Whether an area says its name at each number or once is not known.)
        let names_itself = |node: Node| {
            let mut all = node.descendants().filter(|n| is(*n, "showSerName"));
            all.any(|shown| flag(shown, "val") != Some(false))
        };
        if self.unsaid || groups.iter().any(|group| group.kind == Kind::Area && names_itself(group.node)) {
            return None;
        }
        if self.crowded {
            // All of it is there, but not all of it can be read: the file's own picture is better.
            if self.pictured {
                return None;
            }
            self.cx.flag(t("notices.pptx.labels_overlap", "numbers in a chart run into each other"));
        }
        if let Some((said, look, area, made)) = title {
            let stand = Stand { fit: true, made, ..MIDDLE };
            self.say("Chart title".to_owned(), &said, &look, area, stand);
        }
        if let Some((node, keys, area, look)) = legend {
            self.legend_drawn(node, &keys, area, &look);
        }
        Some(())
    }

    /// The room the title and the legend leave for a plot the file has no place for. `rooms`: what
    /// there was at first, with the title, and with the legend too.
    fn left_free(
        &self,
        chart: Node,
        title: Option<f64>,
        legend: Option<&(Node<'n, 'p>, Vec<Key<'n>>, Area, Level)>,
        rooms: [Area; 3],
    ) -> Area {
        let point = |points: f64| points * self.unit;
        let [whole, titled, both] = rooms;
        let (mut left, mut right) = (self.space.x + point(own::LEFT), self.space.right() - point(own::RIGHT));
        let (mut top, mut bottom) = (whole.y, self.space.bottom() - point(own::BOTTOM));
        if titled.y > whole.y {
            // (One somebody moved is where it is.)
            let moved = child(chart, "title").and_then(manual).is_some();
            let high = title.filter(|_| !moved).map(|high| self.space.y + point(own::TOP) + high / LINE * own::LINE);
            top = high.unwrap_or(titled.y);
        }
        if let Some((_, _, area, look)) = legend {
            let size = points(look) * self.unit;
            let high = area.h / (self.line_height(look) * 1.15) * size * own::LINE + size * own::LEGEND_UNDER;
            let beside = area.w + point(own::LEGEND.0 + own::LEGEND.1);
            if both.right() < titled.right() {
                right = self.space.right() - beside;
            } else if both.x > titled.x {
                left += beside;
            } else if both.y > titled.y {
                top += high;
            } else if both.bottom() < titled.bottom() {
                bottom -= high;
            }
        }
        Area { x: left, y: top, w: right - left, h: bottom - top }.kept(whole)
    }

    /// The same for a pie or a ring, which stands in the middle of its room. A title or a legend
    /// somebody moved takes as much as if it were still in its place.
    fn free_round(
        &self,
        chart: Node,
        title: Option<f64>,
        legend: Option<&(Node<'n, 'p>, Vec<Key<'n>>, Area, Level)>,
        [titled, both]: [Area; 2],
    ) -> Area {
        let point = |points: f64| points * self.unit;
        let mut free = self.space;
        let over = child(chart, "title").is_some_and(|title| on(title, "overlay") == Some(true));
        if let Some(high) = title.filter(|_| !over) {
            let high = point(own::ROUND_TITLE) + high / LINE * own::LINE;
            (free.y, free.h) = (free.y + high, free.h - high);
        }
        if let Some((_, _, area, look)) = legend {
            let size = points(look) * self.unit;
            let high = area.h / (self.line_height(look) * 1.15) * size * own::LINE + size * own::LEGEND_UNDER;
            let beside = area.w - size * (own::KEY - own::ROUND_KEY) + point(own::ROUND_LEGEND);
            if both.right() < titled.right() {
                free.w -= beside;
            } else if both.x > titled.x {
                (free.x, free.w) = (free.x + beside, free.w - beside);
            } else if both.y > titled.y {
                (free.y, free.h) = (free.y + high, free.h - high);
            } else if both.bottom() < titled.bottom() {
                free.h -= high;
            }
        }
        let edge = point(own::ROUND);
        let room = Area { x: free.x + edge, y: free.y + edge, w: free.w - 2.0 * edge, h: free.h - 2.0 * edge };
        room.kept(self.space)
    }

    /// How wide words come out in the typeface the file names, as near as can be said without it.
    fn wide(&self, words: &str, look: &Level) -> f64 {
        let named = look.font.as_deref().filter(|font| !font.is_empty()).unwrap_or(&self.cx.theme.minor);
        let calibri = named.get(..7).is_some_and(|start| start.eq_ignore_ascii_case("calibri"));
        self.size(look) * if calibri { ems_of_calibri(words) } else { ems(words) }
    }

    fn axes(&self, area: Node<'n, 'p>) -> Vec<Axis<'n, 'p>> {
        let found = area.children().filter(|n| matches!(n.tag_name().name(), "catAx" | "dateAx" | "valAx"));
        found
            .take(MOST_GROUPS)
            .map(|node| Axis {
                id: says(node, "axId").unwrap_or(""),
                flat: matches!(says(node, "axPos"), Some("b" | "t")),
                along: Along::Names { count: 0, ends: false },
                turned: child(node, "scaling").and_then(|s| says(s, "orientation")) == Some("maxMin"),
                gone: on(node, "delete") == Some(true),
                look: self.look(Some(node), &self.base),
                node: Some(node),
                unit: child(node, "dispUnits").and_then(Self::counted_in).unwrap_or(1.0),
                ..self.no_axis()
            })
            .collect()
    }

    /// What an axis counts in, as a number.
    fn counted_in(units: Node) -> Option<f64> {
        let own = number(units, "custUnit").filter(|unit| *unit > 0.0);
        own.or_else(|| {
            const UNITS: [(&str, f64); 9] = [
                ("hundreds", 1e2),
                ("thousands", 1e3),
                ("tenThousands", 1e4),
                ("hundredThousands", 1e5),
                ("millions", 1e6),
                ("tenMillions", 1e7),
                ("hundredMillions", 1e8),
                ("billions", 1e9),
                ("trillions", 1e12),
            ];
            let said = says(units, "builtInUnit")?;
            UNITS.iter().find(|(name, _)| *name == said).map(|(_, unit)| *unit)
        })
    }

    fn no_axis(&self) -> Axis<'n, 'p> {
        Axis {
            node: None,
            id: "",
            flat: false,
            along: Along::Names { count: 0, ends: false },
            turned: false,
            gone: true,
            look: self.base.clone(),
            code: String::new(),
            crossing: 0.0,
            labels: Vec::new(),
            fit: Fit::default(),
            dates: None,
            unit: 1.0,
        }
    }

    /// The bars, lines and so on of the plot, with their series. Counted before their numbers are
    /// taken.
    fn groups(&mut self, area: Node<'n, 'p>, axes: &mut Vec<Axis<'n, 'p>>) -> Option<Vec<Group<'n, 'p>>> {
        let mut groups = Vec::new();
        let (mut numbers, mut count) = (0, 0);
        let mut nameless = false;
        for node in area.children().filter(|n| n.tag_name().name().ends_with("Chart")) {
            let kind = match node.tag_name().name() {
                "bar3DChart" if !flattens(node) => return None,
                "barChart" | "bar3DChart" => Kind::Bars,
                // (Lines in 3-D are bands, each behind the other.)
                "lineChart" => Kind::Lines,
                "areaChart" | "area3DChart" => Kind::Area,
                "scatterChart" => Kind::Scatter,
                "pieChart" | "pie3DChart" => Kind::Pie,
                "doughnutChart" => Kind::Ring,
                _ => return None,
            };
            // (In 3-D those that aren't on each other stand one behind the other.)
            if is(node, "area3DChart") && !matches!(says(node, "grouping"), Some("stacked" | "percentStacked")) {
                return None;
            }
            let round = matches!(kind, Kind::Pie | Kind::Ring);
            // (Of areas only one was seen beside a good picture of the original program's.)
            if kind == Kind::Area {
                self.ask_to_compare();
            }
            count += children(node, "ser").take(MOST_SERIES + 1).count();
            if groups.len() == MOST_GROUPS || count > MOST_SERIES {
                return None;
            }
            let mut series = Vec::new();
            for ser in children(node, "ser") {
                let values = cache(child(ser, if kind == Kind::Scatter { "yVal" } else { "val" }));
                numbers += values.count.max(1);
                // (For each number its series is looked through, and its label, in each size, is held against the others.)
                let labels = if round { PIES.len() } else { LABELS.len() } * numbers.min(MOST_POINTS);
                let work = values.count.min(MOST_POINTS) * (ser.children().count() + labels);
                if !self.cx.reader.counts.may_draw(work) {
                    return None;
                }
                if numbers > MOST_POINTS || !self.cx.reader.counts.add(|now| &mut now.shapes, values.count) {
                    return None;
                }
                // Without one of its numbers a chart would say something else: what stands on it comes
                // down, and shares change. (A list with nothing in it is a column nobody filled in;
                // none at all is one that wasn't kept. Whether a line goes on past a cell with an
                // error in it depends on the error.)
                if !values.kept || values.unread(kind != Kind::Bars) {
                    return None;
                }
                let refers = |name| child(ser, name).filter(|list| !cache(Some(*list)).kept).is_some();
                nameless |= refers("cat");
                // (Points whose places across weren't kept would stand anywhere.)
                if kind == Kind::Scatter && (refers("xVal") || unread_across(ser)) {
                    return None;
                }
                let read = self.series(ser, &values, count - 1)?;
                // (Nor is there a place for a point whose number across isn't there.)
                let across = |at: usize| read.across.get(at).is_some_and(Option::is_some);
                if kind == Kind::Scatter && (0..read.values.len()).any(|at| read.values[at].is_some() && !across(at)) {
                    return None;
                }
                series.push(read);
            }
            series.sort_by_key(|ser| ser.order);
            let lying = kind == Kind::Bars && says(node, "barDir") == Some("bar");
            let (along, up) = if round { (0, 0) } else { self.axes_of(node, kind, axes) };
            groups.push(Group {
                node,
                kind,
                stack: match says(node, "grouping") {
                    _ if round || kind == Kind::Scatter => Stack::None,
                    Some("stacked") => Stack::On,
                    Some("percentStacked") => Stack::Shares,
                    _ => Stack::None,
                },
                lying,
                varied: kind != Kind::Area && on(node, "varyColors").unwrap_or(round),
                series,
                along,
                up,
                unit: axes.get(up).map_or(1.0, |axis| axis.unit),
                unit_across: axes.get(along).map_or(1.0, |axis| axis.unit),
            });
        }
        if !groups.iter().flat_map(|group: &Group| &group.series).any(|s| s.values.iter().any(Option::is_some)) {
            return None;
        }
        // Of charts laid over each other only columns with a line, or with points, and areas with a
        // line are drawn. (Lying bars run the other way than a line, and a chart has one way for all.)
        let alike = |group: &Group| (group.kind, group.lying) == (groups[0].kind, groups[0].lying);
        let columns_with = |other: Kind| groups.iter().all(|g| (g.kind == Kind::Bars && !g.lying) || g.kind == other);
        let areas_with_lines = groups.iter().all(|group| matches!(group.kind, Kind::Area | Kind::Lines));
        if !groups.iter().all(alike) && !areas_with_lines && !columns_with(Kind::Lines) && !columns_with(Kind::Scatter)
        {
            return None;
        }
        // (One series' names are enough for all.)
        if nameless && categories(groups.iter().map(|group: &Group| group.node)).count == 0 {
            return None;
        }
        self.many = count;
        if count > 1 {
            groups.iter_mut().filter(|g| !matches!(g.kind, Kind::Pie | Kind::Ring)).for_each(|g| g.varied = false);
        }
        Some(groups)
    }

    fn series(&self, node: Node<'n, 'p>, values: &Cache<'n>, last: usize) -> Option<Series<'n, 'p>> {
        let place = |name| number(node, name).filter(|v| *v >= 0.0).map(|v| v as usize);
        let index = place("idx").unwrap_or(last);
        let name = cache(child(node, "tx")).points.first().map(|(_, words, _)| *words);
        let name = name.or_else(|| child(child(node, "tx")?, "v")?.text());
        let name: Option<String> =
            name.filter(|name| !name.trim().is_empty()).map(|name| name.chars().take(LONGEST_NAME).collect());
        let by_place = |list: Option<Node<'n, 'p>>, name: &'static str| -> HashMap<usize, Node<'n, 'p>> {
            let all = list.into_iter().flat_map(|list| children(list, name));
            all.filter_map(|n| Some((says(n, "idx")?.trim().parse().ok()?, n))).collect()
        };
        let cells = child(node, "extLst")
            .into_iter()
            .flat_map(|list| children(list, "ext"))
            .find_map(|ext| child(child(ext, "datalabelsRange")?, "dlblRangeCache"));
        let across = cache(child(node, "xVal"));
        let mut xs = across.numbers();
        // Names across, or nothing: the places, from one.
        if !across.are_numbers || xs.iter().all(Option::is_none) {
            xs = (1..=values.count).map(|at| Some(at as f64)).collect();
        }
        if across.count > MOST_POINTS {
            return None;
        }
        Some(Series {
            node,
            index,
            order: place("order").unwrap_or(last),
            named: name.is_some(),
            name: name.unwrap_or_else(|| {
                let number = index.saturating_add(1).to_string();
                tf("notices.pptx.chart_series", "Series {number}", &[("number", &number)])
            }),
            values: values.numbers(),
            code: values.code,
            codes: values.points.iter().filter_map(|(at, _, code)| Some((*at, (*code)?))).collect(),
            across: xs,
            code_across: if across.are_numbers { across.code } else { "General" },
            points: by_place(Some(node), "dPt"),
            labels: by_place(child(node, "dLbls"), "dLbl"),
            cells: cells.map(listed).unwrap_or_default().into_iter().map(|(at, words, _)| (at, words)).collect(),
        })
    }

    /// The two axes of a group. One it names but the file lacks is put in, not shown.
    fn axes_of(&self, group: Node<'n, 'p>, kind: Kind, axes: &mut Vec<Axis<'n, 'p>>) -> (usize, usize) {
        let ids: Vec<&str> = children(group, "axId").take(3).filter_map(|id| id.attribute("val")).collect();
        let own = |axes: &[Axis], names: bool, not: Option<usize>| {
            axes.iter().enumerate().position(|(at, axis)| {
                let of_names = axis.node.is_some_and(|n| !is(n, "valAx"));
                Some(at) != not && !axis.id.is_empty() && ids.contains(&axis.id) && of_names == names
            })
        };
        let (along, up) = if kind == Kind::Scatter {
            let flat = axes.iter().position(|axis| axis.flat && !axis.id.is_empty() && ids.contains(&axis.id));
            let along = flat.or_else(|| own(axes, false, None));
            (along, own(axes, false, along.or(Some(usize::MAX))))
        } else {
            (own(axes, true, None), own(axes, false, None))
        };
        let mut made = |found: Option<usize>| {
            found.unwrap_or_else(|| {
                axes.push(self.no_axis());
                axes.len() - 1
            })
        };
        (made(along), made(up))
    }

    // ---- title and legend --------------------------------------------------------------------

    /// The title with its look and place, and whether its words are made here; the room under it is
    /// what is left.
    fn title(
        &self,
        chart: Node<'n, 'p>,
        groups: &[Group<'n, 'p>],
        room: &mut Area,
    ) -> Option<(Said<'n, 'p>, Level, Area, bool)> {
        let node = child(chart, "title");
        let deleted = on(chart, "autoTitleDeleted");
        let mut all = groups.iter().flat_map(|group| &group.series);
        let only = all.next().filter(|_| all.next().is_none());
        let (said, made) = match node.and_then(|node| child(node, "tx")) {
            Some(tx) => (Self::said(tx)?, false),
            None if deleted == Some(true) || (node.is_none() && deleted.is_none()) => return None,
            // With no words of its own it is the only series' name.
            None => match only {
                Some(only) if only.named => (Said::Plain(only.name.clone()), true),
                _ => {
                    node?;
                    (Said::Plain(t("notices.pptx.chart_title", "Chart Title").to_owned()), true)
                }
            },
        };
        let size = points(&self.base) * LINE;
        let look = self.look(node, &Level { size: Some(size), bold: Some(true), ..self.base.clone() });
        let (wide, high) = self.measured(&said, &look, self.space.w * 0.8);
        let wide = (wide * 1.15 + self.size(&look)).min(self.space.w);
        let mut area = Area { x: self.space.middle().0 - wide / 2.0, y: room.y, w: wide, h: high };
        if let Some(place) = node.and_then(manual) {
            area = place.over(area, self.space);
            area.x = area.x.min(self.space.right() - wide).max(self.space.x);
        }
        let over = node.is_some_and(|node| on(node, "overlay") == Some(true));
        if !over && area.y - self.space.y < self.space.h * 0.3 {
            let below = area.bottom() + self.line_height(&look) * 0.4;
            let taken = (below - room.y).clamp(0.0, room.h * 0.7);
            room.y += taken;
            room.h -= taken;
        }
        Some((said, look, area, made))
    }

    /// The words of a `c:tx`, if it has any.
    fn said(tx: Node<'n, 'p>) -> Option<Said<'n, 'p>> {
        if let Some(rich) = child(tx, "rich") {
            let has = children(rich, "p").any(|p| !paragraph_words(p).trim().is_empty());
            return has.then_some(Said::Rich(tx));
        }
        let words: Vec<&str> = cache(Some(tx)).points.iter().map(|(_, words, _)| *words).collect();
        let words = words.join("\n");
        (!words.trim().is_empty()).then_some(Said::Plain(words))
    }

    #[allow(clippy::type_complexity)]
    fn legend(
        &self,
        node: Node<'n, 'p>,
        groups: &[Group<'n, 'p>],
        room: &mut Area,
    ) -> (Node<'n, 'p>, Vec<Key<'n>>, Area, Level) {
        let look = self.look(Some(node), &self.base);
        let mut keys = Vec::new();
        let place = says(node, "legendPos").unwrap_or("r");
        let beside = !matches!(place, "t" | "b");
        let (out, mut passed) = (left_out(node), 0);
        for group in groups {
            let start = keys.len();
            if group.varied {
                let names = self.names(std::slice::from_ref(&group), None);
                let series = group.series.first();
                let many = names.len().max(series.map_or(0, |s| s.values.len()));
                for at in 0..many {
                    let (name, made) = names.get(at).cloned().unwrap_or_else(|| ((at + 1).to_string(), true));
                    let chain: Vec<Node> = series
                        .into_iter()
                        .flat_map(|s| s.points.get(&at).copied().into_iter().chain([s.node]))
                        .collect();
                    let of = series.map_or(many, |s| s.values.len());
                    let paint = Some(self.paint(&chain, self.colour(at, of)));
                    keys.push(Key { name, made, paint, line: None, marker: None });
                }
            } else {
                for series in &group.series {
                    let own = self.own_colour(group, series, 0);
                    let of_line = matches!(group.kind, Kind::Lines | Kind::Scatter);
                    keys.push(Key {
                        name: series.name.clone(),
                        made: !series.named,
                        paint: (!of_line).then(|| self.paint(&[series.node], own)),
                        line: of_line.then(|| self.series_line(group, series, own)).flatten(),
                        marker: of_line.then(|| self.marker(group, series, None, own)).flatten(),
                    });
                }
            }
            // (Those taken out are counted in the order of the series.)
            let mut at = passed;
            passed += keys.len() - start;
            let mut kept = keys.split_off(start);
            kept.retain(|_| {
                at += 1;
                !out.contains(&(at - 1))
            });
            keys.append(&mut kept);
            // Beside the plot, a stack's names are in the order of the stack.
            if beside && matches!(group.kind, Kind::Bars | Kind::Area) && !group.lying && group.stack != Stack::None {
                keys[start..].reverse();
            }
        }
        let (size, line) = (self.size(&look), self.line_height(&look) * 1.15);
        let one = keys.iter().map(|key| self.wide(&key.name, &look)).fold(0.0, f64::max) + size * own::KEY;
        let edge = own::LEGEND.0 * self.unit;
        let gap = size * 0.6;
        let area = if beside {
            let wide = one.min(self.space.w * 0.4);
            let high = (keys.len() as f64 * line).min(room.h);
            let x = if place == "l" { self.space.x + edge } else { self.space.right() - edge - wide };
            let y = if place == "tr" { room.y } else { room.middle().1 - high / 2.0 };
            Area { x, y, w: wide, h: high }
        } else {
            let across = ((room.w / one).floor().max(1.0) as usize).min(keys.len().max(1));
            let high = (keys.len().div_ceil(across) as f64 * line).min(room.h * 0.4);
            let wide = (one * across as f64).min(room.w);
            let y = if place == "t" { room.y } else { room.bottom() - high };
            Area { x: room.middle().0 - wide / 2.0, y, w: wide, h: high }
        };
        if on(node, "overlay") != Some(true) && !keys.is_empty() {
            match place {
                "t" => (room.y, room.h) = (room.y + area.h + gap, room.h - area.h - gap),
                "b" => room.h -= area.h + gap,
                "l" => (room.x, room.w) = (room.x + area.w + gap, room.w - area.w - gap),
                _ => room.w -= area.w + gap,
            }
        }
        let area = manual(node).map_or(area, |place| place.over(area, self.space));
        (node, keys, area, look)
    }

    fn legend_drawn(&mut self, node: Node<'n, 'p>, keys: &[Key<'n>], area: Area, look: &Level) {
        if keys.is_empty() {
            return;
        }
        self.boxed("Chart legend background", node, area);
        let (mut size, mut line) = (self.size(look), self.line_height(look) * 1.15);
        let one = keys.iter().map(|key| self.wide(&key.name, look)).fold(0.0, f64::max) + size * own::KEY;
        let rows = ((area.h / line + 0.2).floor().max(1.0) as usize).min(keys.len());
        // In as many columns as it takes, or as there is room for.
        let room = (area.w / one + 0.05).floor().max(1.0) as usize;
        let across = keys.len().div_ceil(rows).min(room.max(1));
        let rows = keys.len().div_ceil(across);
        let mut look = look.clone();
        let high = area.h / rows as f64;
        if high < line * 0.95 {
            let less = (high / line).max(0.3);
            look.size = Some(points(&look) * less);
            (size, line) = (size * less, line * less);
        }
        let high = high.min(line * 1.6);
        let top = area.middle().1 - high * rows as f64 / 2.0;
        let wide = area.w / across as f64;
        for (at, key) in keys.iter().enumerate() {
            let (x, y) = (area.x + (at % across) as f64 * wide, top + ((at / across) as f64 + 0.5) * high);
            let name = Self::named(&["legend", &key.name]);
            let words = x + size * 1.2;
            if let Some(paint) = &key.paint {
                self.rectangle(&name, Area::around((x + size * 0.68, y), size * 0.55, size * 0.55), paint);
            }
            if let Some(line) = &key.line {
                self.line(&name, (x, y), (x + size * 1.15, y), line);
            }
            if let Some(marker) = &key.marker {
                self.marked(&name, (x + size * 0.58, y), marker);
            }
            let area = Area { x: words, y: y - high / 2.0, w: (x + wide - words).max(size), h: high };
            let stand = Stand { align: Align::Left, fit: true, made: key.made, ..MIDDLE };
            self.say(name, &Said::Plain(key.name.clone()), &look, area, stand);
        }
    }

    // ---- names, numbers and labels -----------------------------------------------------------

    /// The names under the numbers of some groups, and whether each is made here from a number, which
    /// is written as `code` says, or as the file writes it there.
    fn names(&self, groups: &[&Group<'n, 'p>], code: Option<&str>) -> Vec<(String, bool)> {
        if let [group] = groups
            && group.kind == Kind::Scatter
        {
            return Vec::new();
        }
        let most = categories(groups.iter().map(|group| group.node));
        let mut names = vec![(String::new(), false); most.count.min(MOST_POINTS)];
        for (at, words, own) in &most.points {
            let Some(name) = names.get_mut(*at) else { continue };
            let number = words.trim().parse::<f64>().ok().filter(|v| v.is_finite() && most.are_numbers);
            *name = match number {
                Some(number) => (shown(number, code.or(*own).unwrap_or(most.code), self.calendar), true),
                None => (words.chars().take(LONGEST_NAME).collect(), most.are_numbers),
            };
        }
        for (at, words, _) in most.outer.iter().flatten() {
            if let Some((name, _)) = names.get_mut(*at) {
                name.push('\n');
                name.extend(words.chars().take(LONGEST_NAME));
            }
        }
        names
    }

    /// The label of one number, if it has one: put beside a point, on the side that is `toward`. Gives
    /// where its words are, and whether they are away from there.
    #[allow(clippy::too_many_arguments)]
    fn label(
        &mut self,
        group: &Group<'n, 'p>,
        series: &Series<'n, 'p>,
        at: usize,
        name: &str,
        value: f64,
        share: f64,
        around: Option<Area>,
        place: impl Fn(&str, (f64, f64)) -> (Point, Point),
    ) -> Option<(Area, bool)> {
        let own = series.labels.get(&at).copied();
        let of_series = child(series.node, "dLbls");
        let all = of_series.or_else(|| child(group.node, "dLbls"))?;
        let speaks = own.filter(|own| on(*own, "delete").is_some() || SHOWS.iter().any(|s| child(*own, s).is_some()));
        let from = speaks.unwrap_or(all);
        let cell = series.cells.get(&at).copied();
        let of_cells = |node: Node| {
            let list = child(node, "extLst").into_iter().flat_map(|list| children(list, "ext"));
            list.filter_map(|ext| on(ext, "showDataLabelsRange")).any(|shown| shown)
        };
        if !shows_something(from) && !(on(from, "delete") != Some(true) && of_cells(from) && cell.is_some()) {
            return None;
        }
        self.own_labels.extend(own.map(|own| own.id()));
        self.unsaid |= own.is_some_and(unsaid);
        let first = |name: &'static str| own.and_then(|own| child(own, name)).or_else(|| child(all, name));
        let code = first("numFmt").filter(|f| flag(*f, "sourceLinked") != Some(true));
        let code = code.and_then(|f| f.attribute("formatCode"));
        let source = series.codes.get(&at).copied().unwrap_or(series.code);
        // (Where the label says both, one for shares is the share's.)
        let shares = !share.is_nan() && on(from, "showPercent") == Some(true);
        let of_number = code.filter(|c| !shares || !in_percent(c)).unwrap_or(source);
        // (PowerPoint has shares in single precision: 22.5 % is a little less in it, and says 22 %.)
        let share = f64::from(share as f32);
        let number = shown(value / group.unit, of_number, self.calendar);
        let percent = shown(share, code.filter(|c| in_percent(c)).unwrap_or("0%"), self.calendar);
        let mut look = self.look(own, &self.look(Some(all), &self.base));
        // (Typed there, or those of a cell it is linked to.)
        let rich = own.and_then(|own| child(own, "tx"));
        let stand = Stand { made: true, ..MIDDLE };
        let (said, stand) = match rich {
            Some(tx) if !tx.descendants().any(stands_for) => {
                let said = Self::said(tx)?;
                (said, Stand { made: false, ..stand })
            }
            Some(tx) => {
                let runs = tx.descendants().filter(|n| is(*n, "p")).map(|paragraph| {
                    let runs =
                        paragraph_parts(paragraph).into_iter().filter(|n| matches!(n.tag_name().name(), "r" | "fld"));
                    runs.map(|run| match run.attribute("type").filter(|_| stands_for(run)) {
                        Some("VALUE" | "YVALUE") => number.clone(),
                        Some("CATEGORYNAME" | "XVALUE") => name.to_owned(),
                        Some("SERIESNAME") => series.name.clone(),
                        Some("PERCENTAGE") => percent.clone(),
                        Some(_) => cell.unwrap_or("").chars().take(LONGEST_NAME).collect(),
                        None => children(run, "t").filter_map(|t| t.text()).collect(),
                    })
                    .collect::<String>()
                });
                let words = runs.collect::<Vec<_>>().join("\n");
                if let Some(said) = tx.descendants().find(|n| is(*n, "rPr")) {
                    look.overlay_run(said, &self.cx.colours(), self.cx.theme);
                }
                // Those that are the file's own are counted there.
                own_words(tx, &mut self.made, -1);
                (Said::Plain(words), stand)
            }
            None => {
                let shows = |name| on(from, name) == Some(true);
                let words = [
                    cell.filter(|_| of_cells(from)).unwrap_or(""),
                    if shows("showSerName") { &series.name } else { "" },
                    if shows("showCatName") { name } else { "" },
                    if shows("showVal") { &number } else { "" },
                    if shows("showPercent") && !share.is_nan() { &percent } else { "" },
                ];
                let between = child(from, "separator").or_else(|| child(all, "separator")).and_then(|s| s.text());
                let words: Vec<&str> = words.into_iter().filter(|words| !words.is_empty()).collect();
                (Said::Plain(words.join(between.filter(|b| b.len() <= 8).unwrap_or(", "))), stand)
            }
        };
        if matches!(&said, Said::Plain(words) if words.trim().is_empty()) {
            return None;
        }
        let shift = own.and_then(manual);
        let moved = |by: Option<f64>, long: f64| by.unwrap_or(0.0) * long;
        look.size = Some(points(&look) * self.less);
        let (wide, high) = self.measured(&said, &look, self.space.w * 0.25);
        let size = self.size(&look);
        let (box_wide, box_high, gap) = (wide * 1.1 + size * 0.5, high * 1.05, size * 0.2);
        let said_place = first("dLblPos").and_then(|p| p.attribute("val")).unwrap_or("");
        // (Where somebody moved the label of a slice to is counted from beside the slice, also when it
        // would otherwise be in it.)
        let fitted = !share.is_nan() && matches!(said_place, "" | "bestFit");
        let said_place = if fitted && shift.is_some() { "outEnd" } else { said_place };
        let (point, toward) = place(said_place, (box_wide, box_high));
        let mut middle = (
            point.0 + toward.0 * (box_wide / 2.0 + gap) + moved(shift.as_ref().and_then(|s| s.x), self.space.w),
            point.1 + toward.1 * (box_high / 2.0 + gap) + moved(shift.as_ref().and_then(|s| s.y), self.space.h),
        );
        // One nobody moved stays on the chart.
        if let Some(around) = around.filter(|_| shift.is_none()) {
            let kept = |at: f64, long: f64, from: f64, to: f64| at.min(to - long / 2.0).max(from + long / 2.0);
            let on_it = (
                kept(middle.0, box_wide, around.x, around.right()),
                kept(middle.1, box_high, around.y, around.bottom()),
            );
            // (A little beside its place is no matter.)
            self.outside |= (on_it.0 - middle.0).abs().max((on_it.1 - middle.1).abs()) > size * 0.75;
            middle = on_it;
        }
        // "3.3" and "3.2" with nothing between them read as one number. Side by side in one line
        // they need as much room between them as two words have. (Of a slice's label only what is over
        // its first line and under its last is no matter.)
        let inked = if share.is_nan() { high * 0.7 } else { high - self.line_height(&look) * 0.3 };
        let words_at = |middle: Point| Area::around(middle, wide + size * 0.15, inked);
        let meets = |middle: Point| {
            let apart = Area::around(middle, wide + size * 0.45, inked);
            self.labelled.iter().any(|other| {
                let in_line = (other.middle().1 - middle.1).abs() < size * 0.3;
                other.meets(if in_line { apart } else { words_at(middle) })
            })
        };
        let (mut crowded, mut away) = (meets(middle), shift.is_some());
        // Beside a slice it goes along the edge until it is free, as long as a line can lead back to it.
        if crowded && fitted && shift.is_none() && toward != (0.0, 0.0) && on(all, "showLeaderLines") == Some(true) {
            let step = self.line_height(&look) * 0.25;
            let along = |far: f64| (middle.0 - toward.1 * far, middle.1 + toward.0 * far);
            let on_it = |at: Point| {
                around.is_none_or(|around| {
                    let area = Area::around(at, box_wide, box_high);
                    area.x >= around.x
                        && area.right() <= around.right()
                        && area.y >= around.y
                        && area.bottom() <= around.bottom()
                })
            };
            let free = (1..=16)
                .flat_map(|n| [f64::from(n) * step, -f64::from(n) * step])
                .map(along)
                .find(|at| on_it(*at) && !meets(*at));
            if let Some(free) = free {
                (middle, crowded, away) = (free, false, true);
                self.slid = true;
            }
        }
        self.crowded |= crowded;
        let (area, words) = (Area::around(middle, box_wide, box_high), words_at(middle));
        self.labelled.push(words);
        let called = Self::named(&["label", &series.name, name]);
        let behind = self.cx.look(&own.into_iter().chain([all]).collect::<Vec<_>>(), false);
        self.rectangle(&called, area, &Paint { fill: behind.fill, stroke: behind.stroke, ..Paint::default() });
        self.say(called, &said, &look, area, stand);
        Some((words, away))
    }

    /// A series' own line, if it shows.
    fn series_line(&self, group: &Group, series: &Series, own: Rgba) -> Option<Pen> {
        let bare = group.kind == Kind::Scatter && says(group.node, "scatterStyle") == Some("marker");
        if bare && child(series.node, "spPr").and_then(|p| child(p, "ln")).is_none() {
            return None;
        }
        self.stroke(&[series.node], own, 2.25)
    }

    /// The mark on a series' numbers, or on one of them.
    fn marker(&self, group: &Group, series: &Series<'n, 'p>, at: Option<usize>, own: Rgba) -> Option<Marker<'n>> {
        const TURN: [&str; 9] = ["diamond", "square", "triangle", "x", "star", "circle", "plus", "dot", "dash"];
        let of_series = child(series.node, "marker");
        let point = at.and_then(|at| series.points.get(&at)).copied();
        let of_point = point.and_then(|point| child(point, "marker"));
        let first = |name| [of_point, of_series].into_iter().flatten().find_map(|marker| says(marker, name));
        let shown = match group.kind {
            Kind::Scatter => !matches!(says(group.node, "scatterStyle"), Some("line" | "smooth" | "none")),
            _ => on(group.node, "marker") == Some(true),
        };
        let symbol = match first("symbol") {
            Some("none") => return None,
            Some("auto" | "picture") => TURN[series.index % TURN.len()],
            Some(symbol) => symbol,
            None if shown => TURN[series.index % TURN.len()],
            None => return None,
        };
        // (PowerPoint draws one of no said size larger than the 5 points the format has for it.)
        let points = first("size").and_then(|size| size.trim().parse::<f64>().ok()).unwrap_or(7.0).clamp(2.0, 72.0);
        // Its own look, else the colour of the number's or the series' line.
        let line = point.into_iter().chain([series.node]).collect::<Vec<_>>();
        let colour = self.stroke(&line, own, 1.0).map_or(own, |line| line.stroke.color);
        let chain: Vec<Node> = [of_point, of_series].into_iter().flatten().collect();
        let look = self.cx.look(&chain, false);
        let paint =
            Paint { fill: Some(look.fill.unwrap_or(Fill::Solid(colour))), stroke: look.stroke, ..Paint::default() };
        Some(Marker { symbol, size: points * self.unit, paint })
    }

    fn marked(&mut self, name: &str, (x, y): Point, marker: &Marker) {
        let (size, half) = (marker.size, marker.size / 2.0);
        let whole = Area::around((x, y), size, size);
        let shape = match marker.symbol {
            "square" => Shape::Rectangle,
            "diamond" => Shape::Rhombus,
            "triangle" => Shape::Triangle,
            "dash" => return self.rectangle(name, Area::around((x, y), size, size / 4.0), &marker.paint),
            "dot" => return self.rectangle(name, Area::around((x, y), half, size / 4.0), &marker.paint),
            "x" | "star" | "plus" => {
                let filled = if let Some(Fill::Solid(colour)) = marker.paint.fill { Some(colour) } else { None };
                let Some(color) = marker.paint.stroke.map(|s| s.color).or(filled) else { return };
                let stroke = &Pen::plain(StrokeLook { width: (size / 6.0).max(1.0) as f32, color });
                if marker.symbol != "plus" {
                    self.line(name, (x - half, y - half), (x + half, y + half), stroke);
                    self.line(name, (x - half, y + half), (x + half, y - half), stroke);
                }
                if marker.symbol != "x" {
                    self.line(name, (x, y - half), (x, y + half), stroke);
                }
                if marker.symbol == "plus" {
                    self.line(name, (x - half, y), (x + half, y), stroke);
                }
                return;
            }
            _ => Shape::Ellipse,
        };
        self.shape(name, whole, &marker.paint, shape);
    }

    // ---- axes --------------------------------------------------------------------------------

    /// How names fit side by side, each with so much room: as they are, broken into lines, turned,
    /// smaller, and only then some of them left out. `None` when the file turns them so that some run
    /// off the chart's side whatever is done.
    fn fitted(&self, axis: &Axis, plot: Area, band: f64, limit: f64) -> Option<Fit> {
        /// Smaller than this share of their size, names are hard to read.
        const LEAST: f64 = 0.6;
        let look = &axis.look;
        let (size, line) = (self.size(look), self.line_height(look));
        let own = points(look);
        let said = axis.node.and_then(|node| number(node, "tickLblSkip")).filter(|n| *n >= 1.0).map(|n| n as usize);
        let every = said.unwrap_or(1);
        let room = band * every as f64;
        let longest = axis.labels.iter().map(|(_, words, _)| broken(words, f64::MAX, size).0).fold(0.0, f64::max);
        let left = |least: f64| if said.is_some() { every } else { (least / band).ceil().max(1.0) as usize };
        // Turned, as large as they can be with each of them inside the chart.
        let turned = |turn: f64, most: f64, least: f64, every: usize| {
            let (sin, cos) = (turn.to_radians().sin().abs(), turn.to_radians().cos().abs());
            let as_large = |less: f64, limit: f64| {
                let (size, line) = (size * less, line * less);
                let thick = (turned_long(longest, size) * sin + line * cos).min(limit);
                let lines = (band * every as f64 * sin / line).clamp(1.0, 3.0) as usize;
                let fit = Fit { turn, size: own * less, every, thick, lines };
                let mut shown = axis.labels.iter().step_by(every).filter(|(_, words, _)| !words.trim().is_empty());
                let fits = |x, words: &str| self.turned_words(&fit, axis.far(), x, words, size, line).is_some();
                shown.all(|(value, words, _)| fits(plot.x + axis.at(*value) * plot.w, words)).then_some(fit)
            };
            let sizes = || (0..=4).map(|n| most - 0.1 * f64::from(n)).filter(|less| *less > least - 1e-6);
            // (What only runs too far down is made to fit the room there, however small that is.)
            sizes().find_map(|less| as_large(less, limit)).or_else(|| {
                let fit = sizes().find_map(|less| as_large(less, f64::MAX))?;
                Some(Fit { thick: fit.thick.min(limit), ..fit })
            })
        };
        let close = line * 0.8;
        match axis.node.and_then(Self::turn) {
            Some(turn) if turn.abs() > 1.0 => {
                let less = (room / close).clamp(LEAST, 1.0);
                return turned(turn, less, LEAST, if room < close * LEAST { left(close * LEAST) } else { every });
            }
            _ => {}
        }
        let as_it_is = |less: f64| {
            let widest = axis
                .labels
                .iter()
                .flat_map(|(_, words, _)| words.split_whitespace())
                .map(|word| ems(word) * size * less)
                .fold(0.0, f64::max);
            let lines =
                axis.labels.iter().map(|(_, words, _)| broken(words, room * 0.92, size * less).1).max().unwrap_or(1);
            (widest <= room * 0.92 && lines <= 4).then(|| Fit {
                size: own * less,
                every,
                thick: (lines as f64 * line * less).min(limit),
                ..Fit::default()
            })
        };
        if let Some(fits) = as_it_is(1.0) {
            return Some(fits);
        }
        if axis.node.and_then(Self::turn).is_some() {
            // The file says they aren't turned.
            let thick = (line * 0.75).min(limit);
            let fewer = Fit { size: own * 0.75, every: left(longest * 0.8), thick, ..Fit::default() };
            return Some(as_it_is(0.75).unwrap_or(fewer));
        }
        // Slanting if they stay inside the chart, else upright.
        if room >= line
            && let Some(slanting) = turned(-45.0, 1.0, 0.8, every)
        {
            return Some(slanting);
        }
        if room >= close * LEAST {
            turned(-90.0, (room / close).min(1.0), LEAST, every)
        } else {
            turned(-90.0, LEAST, LEAST, left(close * LEAST))
        }
    }

    /// How a turned name stands at its place along an axis: how long its box is, and how many lines
    /// it has. `None` when it would run off the chart, or further from the plot than there is room.
    fn turned_words(&self, fit: &Fit, far: bool, x: f64, words: &str, size: f64, line: f64) -> Option<(f64, usize)> {
        (1..=fit.lines.max(1)).find_map(|lines| {
            let room = self.turned_room(fit, far, x, line * lines as f64);
            let (wide, count) = broken(words, (room - size * 0.3) / 1.12, size);
            let long = turned_long(wide, size);
            (count <= lines && long <= room + 1e-6).then_some((long, count))
        })
    }

    /// How long the box of a turned name may be, when it is so high.
    fn turned_room(&self, fit: &Fit, far: bool, x: f64, high: f64) -> f64 {
        let (sin, cos) = fit.turn.to_radians().sin_cos();
        let to_right = ((sin > 0.0) != far) == (cos > 0.0);
        let side = if to_right { self.space.right() - x } else { x - self.space.x };
        let (sin, cos) = (sin.abs(), cos.abs());
        let aside = if cos < 0.01 { f64::MAX } else { (side - high / 2.0 * sin) / cos };
        aside.min((fit.thick - high * cos) / sin.max(0.015))
    }

    /// How much room an axis' title takes, with the gap to its words.
    fn title_room(&self, axis: &Axis<'n, 'p>, long: f64) -> Option<(Said<'n, 'p>, Level, f64, f64)> {
        let node = axis.node.filter(|_| !axis.gone).and_then(|node| child(node, "title"))?;
        let said = Self::said(child(node, "tx")?)?;
        let look = self.look(Some(node), &Level { bold: Some(true), ..self.base.clone() });
        let turn = Self::turn(node).unwrap_or(if axis.flat { 0.0 } else { -90.0 });
        let (wide, high) = self.measured(&said, &look, long);
        let room = if (turn.abs() > 45.0) == axis.flat { wide } else { high };
        Some((said, look, turn, room + self.size(&Level::default()) * GAP))
    }

    /// What says that an axis counts in thousands, or the like, where the file has that shown: its
    /// words, whether they are made here, their look and turn, and how large they are.
    #[allow(clippy::type_complexity)]
    fn unit_said(&self, axis: &Axis<'n, 'p>) -> Option<(Said<'n, 'p>, bool, Level, f64, (f64, f64))> {
        let units = child(axis.node.filter(|_| !axis.gone)?, "dispUnits")?;
        let node = child(units, "dispUnitsLbl")?;
        let own = child(node, "tx").and_then(Self::said);
        let made = own.is_none();
        let said = own.unwrap_or_else(|| {
            Said::Plain(match says(units, "builtInUnit").filter(|_| child(units, "custUnit").is_none()) {
                Some("hundreds") => t("notices.pptx.chart_hundreds", "Hundreds").to_owned(),
                Some("thousands") => t("notices.pptx.chart_thousands", "Thousands").to_owned(),
                Some("millions") => t("notices.pptx.chart_millions", "Millions").to_owned(),
                Some("billions") => t("notices.pptx.chart_billions", "Billions").to_owned(),
                Some("trillions") => t("notices.pptx.chart_trillions", "Trillions").to_owned(),
                _ => format!("x {}", shown(axis.unit, "#,##0.######", self.calendar)),
            })
        });
        let look = self.look(Some(node), &Level { bold: Some(true), ..self.base.clone() });
        let turn = Self::turn(node).unwrap_or(if axis.flat { 0.0 } else { -90.0 });
        let (wide, high) = self.measured(&said, &look, self.space.w * 0.3);
        Some((said, made, look, turn, (wide * 1.12 + self.size(&self.base), high)))
    }

    /// The room those words take beside the axis.
    fn unit_room(&self, axis: &Axis<'n, 'p>) -> f64 {
        self.unit_said(axis).map_or(
            0.0,
            |(.., turn, (wide, high))| {
                if (turn.abs() > 45.0) == axis.flat { wide } else { high }
            },
        )
    }

    /// Gives each axis what it runs over, and the words along it.
    fn scaled(&mut self, groups: &[Group<'n, 'p>], axes: &mut [Axis<'n, 'p>], room: Area) -> Option<()> {
        for at in 0..axes.len() {
            let on_it: Vec<&Group> = groups.iter().filter(|group| group.along == at || group.up == at).collect();
            let Some(first) = on_it.first() else { continue };
            let along = first.along == at;
            axes[at].flat = along != first.lying;
            let node = axes[at].node;
            if along && on_it.iter().any(|group| group.kind != Kind::Scatter) {
                let said = node.and_then(|node| child(node, "numFmt"));
                let said = said.filter(|f| flag(*f, "sourceLinked") != Some(true));
                let code = said.and_then(|f| f.attribute("formatCode"));
                let names = self.names(&on_it, code);
                let numbers = on_it.iter().flat_map(|group| &group.series).map(|series| series.values.len()).max();
                let count = names.len().max(numbers.unwrap_or(0));
                // Points stand at the names by their count. One before the first or past the last would
                // be missing, and a date isn't counted so.
                let points = on_it.iter().filter(|group| group.kind == Kind::Scatter).flat_map(|group| &group.series);
                let there = points.flat_map(|series| series.across.iter().zip(&series.values));
                let mut places = there.filter_map(|(x, value)| x.filter(|_| value.is_some())).peekable();
                let dates = node.is_some_and(|node| is(node, "dateAx"));
                if places.peek().is_some() && dates || places.any(|x| !(0.5..=count as f64 + 0.5).contains(&x)) {
                    return None;
                }
                let bars = on_it.iter().any(|group| group.kind == Kind::Bars);
                let between = axes[first.up].node.and_then(|node| says(node, "crossBetween"));
                let area = on_it.iter().all(|group| group.kind == Kind::Area);
                let ends = !bars && between.map_or(area, |between| between == "midCat");
                if dates {
                    let cats = categories(on_it.iter().map(|group| group.node));
                    let long = if axes[at].flat { room.w } else { room.h };
                    let filled = on_it.iter().flat_map(|group| &group.series);
                    let filled = filled.filter_map(|s| s.values.iter().rposition(Option::is_some)).max();
                    let filled = filled
                        .max(cats.points.iter().filter(|(_, day, _)| !day.trim().is_empty()).map(|(at, ..)| *at).max())
                        .map_or(0, |last| last + 1);
                    match self.dated(&axes[at], &cats, filled, code, long) {
                        Some((dates, slots, labels)) => {
                            axes[at].along = Along::Names { count: slots, ends };
                            (axes[at].dates, axes[at].labels) = (Some(dates), labels);
                            continue;
                        }
                        // Dates that can't be read would stand as if they were all as far apart.
                        None if cats.are_numbers => return None,
                        None => {}
                    }
                }
                axes[at].along = Along::Names { count, ends };
                axes[at].labels = (0..count)
                    .map(|n| {
                        let (name, made) = names.get(n).cloned().unwrap_or_else(|| {
                            // With no names at all they are numbered.
                            (if names.is_empty() { (n + 1).to_string() } else { String::new() }, true)
                        });
                        (n as f64, name, made)
                    })
                    .collect();
                continue;
            }
            let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
            let mut take = |value: f64| (low, high) = (low.min(value), high.max(value));
            for group in &on_it {
                if along {
                    group.series.iter().flat_map(|series| &series.across).flatten().for_each(|x| take(*x));
                } else {
                    for (_, to) in spans(group, self.zero(group)).into_iter().flatten().flatten() {
                        take(to);
                    }
                }
            }
            let scaling = node.and_then(|node| child(node, "scaling"));
            if ["min", "max", "logBase"].iter().any(|name| unread_end(scaling, name)) {
                return None;
            }
            let asked = Asked {
                min: scaling.and_then(|s| number(s, "min")),
                max: scaling.and_then(|s| number(s, "max")),
                step: node.and_then(|node| number(node, "majorUnit")),
                log: scaling.and_then(|s| number(s, "logBase")),
            };
            let shares = !along && on_it.iter().any(|group| group.stack == Stack::Shares);
            let source = on_it.iter().flat_map(|group| &group.series).next();
            let source = if along {
                source.map_or("General", |series| series.code_across)
            } else {
                source.map_or("General", |series| series.code)
            };
            let said = node.and_then(|node| child(node, "numFmt"));
            axes[at].code = match said.and_then(|f| f.attribute("formatCode")) {
                Some(code) if said.is_some_and(|f| flag(f, "sourceLinked") != Some(true)) => code.to_owned(),
                _ if shares => "0%".to_owned(),
                Some(code) if source == "General" => code.to_owned(),
                _ => source.to_owned(),
            };
            let size = self.size(&axes[at].look);
            let unit = axes[at].unit;
            let written = |value: f64| ems(&shown(value / unit, &axes[at].code, self.calendar)) * size;
            let most = if axes[at].flat {
                let widest = if low <= high { written(low).max(written(high)) } else { size };
                room.w * 0.9 / (widest + size * 1.2).max(size * 2.0)
            } else {
                room.h * 0.9 / (self.line_height(&axes[at].look) * 1.05)
            };
            // (Along the bottom PowerPoint takes the next larger step sooner: 0, 1, … 5 where there would
            // be room for 0.5 too, and 0, 10, … 50 for 5. Up to 100 % wasn't seen.)
            let most = most.clamp(2.0, if axes[at].flat && !shares { 8.0 } else { 10.0 }) as usize;
            let zero = on_it.iter().any(|group| matches!(group.kind, Kind::Bars | Kind::Area));
            let scale = if shares {
                Scale::shares(low, high, most, asked)
            } else {
                Scale::new(low, high, zero && !along, most, asked)
            };
            // The ends the file asks for, or no chart; and so for powers, which nothing below zero has.
            let ends = [(asked.min, scale.min), (asked.max, scale.max)];
            if ends.iter().any(|(asked, end)| asked.is_some_and(|asked| asked != *end))
                || asked.log.is_some() && (scale.log.is_none() || low <= 0.0)
            {
                return None;
            }
            axes[at].along = Along::Numbers(scale);
            axes[at].labels = scale
                .steps()
                .into_iter()
                .map(|value| (value, shown(value / unit, &axes[at].code, self.calendar), true))
                .collect();
        }
        for group in groups {
            let (along, up) = (group.along, group.up);
            axes[along].crossing = axes[up].crossed_by(axes[along].node, self.calendar);
            axes[up].crossing = axes[along].crossed_by(axes[up].node, self.calendar);
        }
        for axis in axes.iter_mut() {
            if axis.gone || axis.label_place() == "none" {
                axis.labels.clear();
            }
        }
        Some(())
    }

    /// Whether a number that isn't there is drawn as nothing.
    fn zero(&self, group: &Group) -> bool {
        self.blanks == "zero" && group.kind == Kind::Lines
    }

    /// Where the numbers are on an axis of dates, how many places it has, and the dates along it.
    /// `None` when one of them has no date.
    #[allow(clippy::type_complexity)]
    fn dated(
        &self,
        axis: &Axis,
        cats: &Cache,
        count: usize,
        code: Option<&str>,
        long: f64,
    ) -> Option<(Dates, usize, Vec<(f64, String, bool)>)> {
        let node = axis.node?;
        let of_name = |name: &str| match says(node, name) {
            Some("days") => Some(Unit::Days),
            Some("months") => Some(Unit::Months),
            Some("years") => Some(Unit::Years),
            _ => None,
        };
        let calendar = self.calendar;
        // (`count`: rows left empty at the end of the sheet need no date.)
        let days = cats.numbers().into_iter().take(count).map(|day| calendar.place(day?, Unit::Days));
        let days = days.collect::<Option<Vec<_>>>()?;
        if days.len() < count || days.is_empty() {
            return None;
        }
        // It counts in what the nearest two are apart, unless the file says.
        let mut sorted = days.clone();
        sorted.sort_unstable();
        sorted.dedup();
        let nearest = sorted.windows(2).map(|two| two[1] - two[0]).min().unwrap_or(1);
        // (No two of them in the same month or year, however far apart: 1 and 30 January.)
        let apart = |unit| {
            let places = sorted.iter().map(|day| calendar.place(*day as f64, unit));
            places.clone().zip(places.skip(1)).all(|(one, next)| one < next)
        };
        let unit = of_name("baseTimeUnit").unwrap_or(match nearest {
            365.. if apart(Unit::Years) => Unit::Years,
            28.. if apart(Unit::Months) => Unit::Months,
            _ => Unit::Days,
        });
        let places = days.iter().map(|day| calendar.place(*day as f64, unit)).collect::<Option<Vec<_>>>()?;
        let end = |name| child(node, "scaling").and_then(|s| number(s, name)).and_then(|v| calendar.place(v, unit));
        let asked = |name| child(node, "scaling").is_some_and(|scaling| child(scaling, name).is_some());
        if ["min", "max"].iter().any(|name| asked(name) && end(name).is_none()) {
            return None;
        }
        let first = end("min").or(places.iter().copied().min())?;
        let last = end("max").or(places.iter().copied().max())?;
        if last < first {
            return None;
        }
        // The first date on it, from which the others along it are counted.
        let start = match unit {
            Unit::Days => first as f64,
            _ => calendar.starts(first, unit),
        };
        let code = code.or_else(|| cats.points.first()?.2).unwrap_or(cats.code);
        let along = |(of, step): (Unit, i64)| -> Vec<(f64, String, bool)> {
            let dates = (0..=MOST_POINTS as i64).map(|n| match of {
                Unit::Days => start + (n * step) as f64,
                Unit::Months => calendar.months_later(start, n * step),
                Unit::Years => calendar.months_later(start, n * step * 12),
            });
            let placed = dates.map_while(|date| Some((calendar.place(date, unit).filter(|at| *at <= last)?, date)));
            placed.map(|(at, date)| ((at - first) as f64, shown(date, code, calendar), true)).collect()
        };
        let asked = number(node, "majorUnit").filter(|step| (1.0..=100_000.0).contains(step));
        let asked = asked.map(|step| (of_name("majorTimeUnit").unwrap_or(Unit::Days).max(unit), step as i64));
        let size = self.size(&axis.look);
        let fits = |labels: &[(f64, String, bool)]| {
            let widest = labels.iter().map(|(_, words, _)| ems(words) * size).fold(0.0, f64::max);
            let each = if axis.flat { widest * 1.15 + size * 0.4 } else { self.line_height(&axis.look) };
            labels.len() as f64 * each <= long
        };
        let labels = asked.map(along).filter(|labels| labels.len() <= MOST_POINTS).unwrap_or_else(|| {
            let mut all = APART.into_iter().filter(|(of, _)| *of >= unit).map(along);
            all.find(|labels| labels.len() <= 2 || fits(labels)).unwrap_or_default()
        });
        let marks = labels.iter().map(|(at, ..)| *at).collect();
        let places = places.into_iter().map(|at| (at - first) as f64).collect();
        Some((Dates { unit, first, places, marks }, (last - first + 1) as usize, labels))
    }

    /// The plot of bars, lines and the like, with its axes. `None` when its names can't be kept on it.
    fn plot(
        &mut self,
        area: Node<'n, 'p>,
        groups: &[Group<'n, 'p>],
        axes: &mut [Axis<'n, 'p>],
        room: Area,
    ) -> Option<()> {
        let place = manual(area);
        let own = place.as_ref().map_or(self.free, |place| place.over(room, self.space));
        self.scaled(groups, axes, own)?;
        let inner = place.as_ref().is_some_and(|place| place.inner);
        let used: Vec<usize> =
            (0..axes.len()).filter(|at| groups.iter().any(|group| group.along == *at || group.up == *at)).collect();
        // What the words beside the plot need, then with the width that leaves, those under it.
        let free = place.is_none();
        self.free_plot = free;
        let mut plot = own;
        for flat in [false, true] {
            let (mut before, mut after) = (0.0_f64, 0.0_f64);
            let these: Vec<usize> = used.iter().copied().filter(|at| axes[*at].flat == flat).collect();
            for at in these {
                let axis = &axes[at];
                let (long, across) = if flat { (plot.w, plot.h) } else { (plot.h, plot.w) };
                let size = self.size(&axis.look);
                let fit = if axis.labels.is_empty() {
                    Fit { size: 1.0, every: 1, ..Fit::default() }
                } else if matches!(axis.along, Along::Numbers(_)) {
                    let widest =
                        axis.labels.iter().map(|(_, words, _)| self.wide(words, &axis.look)).fold(0.0, f64::max);
                    // (A format can have room as wide as a letter at each side of its numbers.)
                    let pads = axis.code.split(';').next().map_or(0, |code| code.matches('_').count().min(2));
                    let thick = match flat {
                        true => self.line_height(&axis.look),
                        false if free => widest + pads as f64 * size * 0.3,
                        false => widest * 1.08,
                    };
                    Fit { size: points(&axis.look), every: 1, thick, ..Fit::default() }
                } else {
                    let band = long * axis.apart();
                    // Where the file says how large the plot is, there is the room beside it.
                    let left = match (flat, axis.far()) {
                        (true, false) => self.space.bottom() - plot.bottom(),
                        (true, true) => plot.y - self.space.y,
                        (false, false) => plot.x - self.space.x,
                        (false, true) => self.space.right() - plot.right(),
                    };
                    let most = if flat { self.space.h * 0.45 } else { self.space.w * 0.38 };
                    let limit = if inner { (left - size * GAP).max(size * 2.0).min(most) } else { most };
                    if flat { self.fitted(axis, plot, band, limit)? } else { self.beside(axis, band, limit, free) }
                };
                let title = self.title_room(axis, long).map_or(0.0, |(.., room)| room) + self.unit_room(axis);
                let past = if free && !flat { size * own::BESIDE.1 } else { 0.0 };
                let words = if fit.thick > 0.0 { fit.thick + size * Self::gap(free, flat, &fit) + past } else { 0.0 };
                let far = axis.far();
                // Words beside an axis inside the plot take less room at its edge.
                let inside = match axis.label_place() {
                    "nextTo" if far => (1.0 - axis.crossing) * across,
                    "nextTo" => axis.crossing * across,
                    _ => 0.0,
                };
                let taken = (words - inside).max(0.0) + title;
                if far {
                    after = after.max(taken)
                } else {
                    before = before.max(taken)
                }
                axes[at].fit = fit;
            }
            if inner {
                continue;
            }
            // (The words at an axis' ends stick out by half.)
            let half = self.size(&self.base) * 0.6;
            if free {
                let ends = |axis: &Axis, flat: bool| axis.flat == flat && !axis.labels.is_empty();
                if flat {
                    let beside = used.iter().map(|at| &axes[*at]).filter(|axis| ends(axis, false));
                    let over = beside.map(|axis| points(&axis.look) * self.unit * own::OVER).fold(0.0, f64::max);
                    plot.y += after.max(over);
                    plot.h -= after.max(over) + before;
                } else {
                    let under = used.iter().map(|at| &axes[*at]).filter(|axis| ends(axis, true));
                    let last = |axis: &Axis| {
                        let at_end = axis.labels.iter().filter(|(value, ..)| axis.at(*value) > 0.99);
                        at_end.map(|(_, words, _)| self.wide(words, &axis.look) / 2.0).fold(0.0, f64::max)
                    };
                    let edge = own::LEGEND.1 * self.unit;
                    let over = (under.map(last).fold(0.0, f64::max) - edge).max(0.0);
                    plot.x += before;
                    plot.w -= before + after.max(over);
                }
            } else if flat {
                plot.y += after.max(half);
                plot.h -= after.max(half) + before.max(half * 0.3);
            } else {
                plot.x += before;
                plot.w -= before + after.max(half);
            }
            plot = plot.kept(own);
        }
        // (A place can be a corner without a width or a height.)
        self.own_plot = place.is_none_or(|place| place.w.is_none() || place.h.is_none()).then_some(plot);
        self.boxed("Chart plot background", area, plot);
        for &at in &used {
            self.grid(&axes[at], plot);
        }
        for wanted in [Kind::Area, Kind::Bars] {
            for group in groups.iter().filter(|group| group.kind == wanted) {
                if wanted == Kind::Area { self.bands(group, axes, plot)? } else { self.bars(group, axes, plot) }
            }
        }
        for &at in &used {
            self.axis_line(&axes[at], plot);
        }
        for group in groups.iter().filter(|group| matches!(group.kind, Kind::Lines | Kind::Scatter)) {
            self.lines(group, axes, plot);
        }
        for &at in &used {
            self.axis_words(&axes[at], plot);
        }
        // All of them are made smaller until none runs into another.
        let (before, made) = (self.items.len(), self.made.clone());
        for less in LABELS {
            self.items.truncate(before);
            self.made.clone_from(&made);
            self.labelled.clear();
            (self.less, self.crowded) = (less, false);
            for group in groups {
                self.labels(group, axes, plot);
            }
            if !self.crowded {
                break;
            }
        }
        Some(())
    }

    /// The gap between an axis and its words, in shares of their size. `free`: of a plot the file has
    /// no place for.
    fn gap(free: bool, flat: bool, fit: &Fit) -> f64 {
        match flat {
            _ if !free || fit.turn != 0.0 => GAP,
            true => own::UNDER,
            false => own::BESIDE.0,
        }
    }

    /// How the names beside a plot of lying bars fit.
    fn beside(&self, axis: &Axis, band: f64, limit: f64, free: bool) -> Fit {
        let (size, line) = (self.size(&axis.look), self.line_height(&axis.look));
        let said = axis.node.and_then(|node| number(node, "tickLblSkip")).filter(|n| *n >= 1.0).map(|n| n as usize);
        let every = said.unwrap_or(1);
        let less = (band * every as f64 / (line * 0.9)).clamp(0.6, 1.0);
        let every = if said.is_none() { (line * 0.9 * 0.6 / band).ceil().max(1.0) as usize } else { every };
        let widest = axis.labels.iter().map(|(_, words, _)| broken(words, f64::MAX, size * less).0).fold(0.0, f64::max);
        let in_look = |words: &str| words.split('\n').map(|line| self.wide(line, &axis.look)).fold(0.0, f64::max);
        let named = axis.labels.iter().map(|(_, words, _)| in_look(words) * less).fold(0.0, f64::max);
        let thick = if free { named } else { widest * 1.12 + size * 0.4 }.min(limit);
        Fit { size: points(&axis.look) * less, every, thick, ..Fit::default() }
    }

    fn point(axis: &Axis, plot: Area, along: f64, across: f64) -> Point {
        if axis.flat {
            (plot.x + along * plot.w, plot.bottom() - across * plot.h)
        } else {
            (plot.x + across * plot.w, plot.bottom() - along * plot.h)
        }
    }

    /// Where the lines of the grid and the marks on an axis are.
    fn stops(axis: &Axis) -> Vec<f64> {
        match axis.along {
            Along::Numbers(scale) => scale.steps().into_iter().map(|value| axis.at(value)).collect(),
            Along::Names { count, ends } => {
                let pieces = if ends { count.saturating_sub(1) } else { count };
                if let Some(dates) = &axis.dates {
                    let share = |at: &f64| at / pieces.max(1) as f64;
                    let turned = |at: f64| if axis.turned { 1.0 - at } else { at };
                    return dates.marks.iter().map(share).chain((!ends).then_some(1.0)).map(turned).collect();
                }
                (0..=pieces).map(|n| n as f64 / pieces.max(1) as f64).collect()
            }
        }
    }

    fn grid(&mut self, axis: &Axis<'n, 'p>, plot: Area) {
        let Some(lines) = axis.node.and_then(|node| child(node, "majorGridlines")) else { return };
        let Some(stroke) = self.stroke(&[lines], self.faint(), 0.75) else { return };
        for at in Self::stops(axis).into_iter().filter(|at| (-1e-6..=1.0 + 1e-6).contains(at)) {
            self.line("Chart grid line", Self::point(axis, plot, at, 0.0), Self::point(axis, plot, at, 1.0), &stroke);
        }
    }

    fn axis_line(&mut self, axis: &Axis<'n, 'p>, plot: Area) {
        /// More marks than this are a smudge.
        const MOST_MARKS: usize = 60;
        let Some(node) = axis.node.filter(|_| !axis.gone) else { return };
        let Some(stroke) = self.stroke(&[node], self.faint(), 0.75) else { return };
        let q = axis.crossing;
        self.line("Chart axis", Self::point(axis, plot, 0.0, q), Self::point(axis, plot, 1.0, q), &stroke);
        let kind = says(node, "majorTickMark").unwrap_or("out");
        let stops = Self::stops(axis);
        if kind == "none" || stops.len() > MOST_MARKS {
            return;
        }
        let long = self.unit * 3.5 * if q > 0.99 { -1.0 } else { 1.0 };
        let (from, to) = match kind {
            "in" => (-long, 0.0),
            "cross" => (-long, long),
            _ => (0.0, long),
        };
        for at in stops {
            let (x, y) = Self::point(axis, plot, at, q);
            // Outwards is down, or to the left.
            let moved = |by: f64| if axis.flat { (x, y + by) } else { (x - by, y) };
            self.line("Chart axis mark", moved(from), moved(to), &Pen::plain(stroke.stroke));
        }
    }

    /// The words along an axis, and its title.
    fn axis_words(&mut self, axis: &Axis<'n, 'p>, plot: Area) {
        let far = axis.far();
        let q = match axis.label_place() {
            "high" => 1.0,
            "low" => 0.0,
            _ => axis.crossing,
        };
        let look = Level { size: Some(axis.fit.size), ..axis.look.clone() };
        let (size, line) = (self.size(&look), self.line_height(&look));
        let free = self.free_plot;
        let gap = self.size(&axis.look) * Self::gap(free, axis.flat, &axis.fit);
        let out = if far { -1.0 } else { 1.0 };
        let every = axis.fit.every.max(1);
        let band = every as f64 * axis.apart();
        let of_names = matches!(axis.along, Along::Names { .. });
        let asked = axis.node.and_then(|node| number(node, "tickLblSkip")).map_or(1, |n| n.max(1.0) as usize);
        let widest = axis.labels.iter().map(|(_, words, _)| broken(words, f64::MAX, size).0).fold(0.0, f64::max);
        for (n, (value, words, made)) in axis.labels.iter().enumerate() {
            if n % every != 0 {
                // One the file wants, but there is no room for it.
                if !*made && n % asked == 0 {
                    count_letters(words, -1, &mut self.made);
                }
                continue;
            }
            if words.trim().is_empty() {
                continue;
            }
            let (x, y) = Self::point(axis, plot, axis.at(*value), q);
            let stand = Stand { fit: of_names, made: *made, ..MIDDLE };
            let (area, stand) = if !axis.flat {
                let high = if of_names { (band * plot.h).max(line) } else { line };
                // (As wide as they may come out in another typeface, a little over the chart's edge too:
                // a name that breaks for that says itself worse.)
                let left = if far { self.space.right() - x } else { x - self.space.x } - gap + size;
                let wide = axis.fit.thick.max(if free { (widest * 1.25).min(left) } else { 0.0 }).max(size);
                let x = if far { x + gap } else { x - gap - wide };
                let align = if far { Align::Left } else { Align::Right };
                (Area { x, y: y - high / 2.0, w: wide, h: high }, Stand { align, ..stand })
            } else if axis.fit.turn == 0.0 {
                let wide = if of_names { band * plot.w } else { ems(words) * size * 1.3 + size };
                let high = axis.fit.thick.max(line);
                let y = if far { y - gap - high } else { y + gap };
                let valign = if far { VAlign::Bottom } else { VAlign::Top };
                (Area { x: x - wide / 2.0, y, w: wide, h: high }, Stand { valign, ..stand })
            } else {
                // Turned words end at their place, or start there when they run down from it.
                let (sin, cos) = axis.fit.turn.to_radians().sin_cos();
                let stands = self.turned_words(&axis.fit, far, x, words, size, line);
                // (One with too little room under the plot gets that, and is made smaller in it.)
                let (long, lines) = stands.unwrap_or_else(|| (self.turned_room(&axis.fit, far, x, line).max(size), 1));
                let high = line * lines as f64;
                let from = (sin > 0.0) != far;
                let to = if from { 1.0 } else { -1.0 };
                let end = (x, y + out * (gap + (high * 0.5 - line * 0.2) * cos.abs()));
                let middle = (end.0 + to * cos * long / 2.0, end.1 + to * sin * long / 2.0);
                let align = if from { Align::Left } else { Align::Right };
                (Area::around(middle, long, high), Stand { align, turn: axis.fit.turn, ..stand })
            };
            self.say(Self::named(&["axis", words]), &Said::Plain(words.clone()), &look, area, stand);
        }
        let words = if axis.fit.thick > 0.0 { axis.fit.thick + gap } else { 0.0 };
        let unit = self.unit_room(axis);
        if let Some((said, made, look, turn, (wide, high))) = self.unit_said(axis) {
            // At the axis' far end, between its numbers and its title.
            let along = if turn.abs() > 45.0 { (high, wide) } else { (wide, high) };
            let past = out * (words + gap * 0.25 + unit / 2.0);
            let edge = Self::point(axis, plot, 1.0, if far { 1.0 } else { 0.0 });
            let middle = if axis.flat {
                (edge.0 - along.0 / 2.0, edge.1 + past)
            } else {
                (edge.0 - past, edge.1 + along.1 / 2.0)
            };
            let stand = Stand { turn, made, fit: true, ..MIDDLE };
            self.say("Chart axis unit".to_owned(), &said, &look, Area::around(middle, wide, high), stand);
        }
        let long = if axis.flat { plot.w } else { plot.h };
        let Some((said, look, turn, _)) = self.title_room(axis, long) else { return };
        let (wide, high) = self.measured(&said, &look, long);
        let wide = wide * 1.12 + self.size(&look);
        let thick = if (turn.abs() > 45.0) == axis.flat { wide } else { high };
        // Outside the plot, past the words.
        let edge = Self::point(axis, plot, 0.5, if far { 1.0 } else { 0.0 });
        let past = out * (words + unit + gap * 0.5 + thick / 2.0);
        let mut area =
            Area::around(if axis.flat { (edge.0, edge.1 + past) } else { (edge.0 - past, edge.1) }, wide, high);
        let half = if turn.abs() > 45.0 { (high / 2.0, wide / 2.0) } else { (wide / 2.0, high / 2.0) };
        if let Some(place) = axis.node.and_then(|node| child(node, "title")).and_then(manual)
            && let (Some(x), Some(y), true) = (place.x, place.y, place.edges[0] && place.edges[1])
        {
            let corner = (self.space.x + x * self.space.w, self.space.y + y * self.space.h);
            area = Area::around((corner.0 + half.0, corner.1 + half.1), wide, high);
        }
        // Not off the chart's edge.
        let (x, y) = area.middle();
        let within = |at: f64, half: f64, from: f64, long: f64| at.min(from + long - half).max(from + half);
        let middle = (within(x, half.0, self.space.x, self.space.w), within(y, half.1, self.space.y, self.space.h));
        let stand = Stand { turn, fit: true, ..MIDDLE };
        self.say("Chart axis title".to_owned(), &said, &look, Area::around(middle, wide, high), stand);
    }

    // ---- series ------------------------------------------------------------------------------

    /// The colour of a series, or of one of its numbers, when it says none.
    fn own_colour(&self, group: &Group, series: &Series, at: usize) -> Rgba {
        if group.varied { self.colour(at, series.values.len()) } else { self.colour(series.index, self.many) }
    }

    /// Where a bar is: its two corners.
    fn bar(group: &Group, axes: &[Axis], at: usize, nth: usize, (from, to): (f64, f64)) -> [f64; 4] {
        let (along, up) = (&axes[group.along], &axes[group.up]);
        let Along::Names { count, .. } = along.along else { return [0.0; 4] };
        let many = if group.stack == Stack::None { group.series.len().max(1) } else { 1 } as f64;
        let share = |name, own: f64, low, high| number(group.node, name).unwrap_or(own).clamp(low, high) / 100.0;
        let over = if many > 1.0 { share("overlap", 0.0, -100.0, 100.0) } else { 0.0 };
        let band = 1.0 / count.max(1) as f64;
        let wide = band / (many - (many - 1.0) * over + share("gapWidth", 150.0, 0.0, 500.0));
        let all = wide * (many - (many - 1.0) * over);
        let nth = if group.stack == Stack::None { nth } else { 0 } as f64;
        let start = along.place(at) * band + (band - all) / 2.0 + nth * wide * (1.0 - over);
        let start = if along.turned { 1.0 - start - wide } else { start };
        let foot = if group.stack == Stack::None { along.crossing } else { up.within(from) };
        [start, start + wide, foot, up.within(to)]
    }

    /// Whether the number with this index is between the ends of an axis of dates.
    fn on_axis(axis: &Axis, at: usize) -> bool {
        let Along::Names { count, .. } = axis.along else { return true };
        axis.dates.is_none() || (0.0..count as f64).contains(&axis.place(at))
    }

    fn bars(&mut self, group: &Group<'n, 'p>, axes: &[Axis<'n, 'p>], plot: Area) {
        let names = &self.names(&[group], None);
        let along = &axes[group.along];
        for (nth, (series, spans)) in group.series.iter().zip(spans(group, false)).enumerate() {
            for (at, span) in spans.iter().enumerate() {
                let Some(span) = span.filter(|_| Self::on_axis(along, at)) else { continue };
                let [a, b, foot, head] = Self::bar(group, axes, at, nth, span);
                let (one, two) = (Self::point(along, plot, a, foot), Self::point(along, plot, b, head));
                let area = Area {
                    x: one.0.min(two.0),
                    y: one.1.min(two.1),
                    w: (one.0 - two.0).abs(),
                    h: (one.1 - two.1).abs(),
                };
                // (On a long axis of dates a bar is thin, but there.)
                let area = match along.flat {
                    true if area.w < 0.5 => Area { x: area.x + area.w / 2.0 - 0.25, w: 0.5, ..area },
                    false if area.h < 0.5 => Area { y: area.y + area.h / 2.0 - 0.25, h: 0.5, ..area },
                    _ => area,
                };
                if area.w < 0.05 || area.h < 0.05 {
                    continue;
                }
                let own = self.own_colour(group, series, at);
                let point = series.points.get(&at).copied();
                let chain: Vec<Node> = point.into_iter().chain([series.node]).collect();
                let mut paint = self.paint(&chain, own);
                let turns =
                    point.and_then(|p| on(p, "invertIfNegative")).or_else(|| on(series.node, "invertIfNegative"));
                if span.1 < span.0
                    && turns == Some(true)
                    && let Some(Fill::Solid(colour)) = paint.fill
                {
                    // Below zero it is empty, with its colour round it.
                    paint.fill = Some(Fill::Solid(self.scheme("bg1").unwrap_or(Rgba::WHITE)));
                    paint.stroke.get_or_insert(StrokeLook { width: self.unit as f32, color: colour });
                }
                let name = names.get(at).map_or("", |(name, _)| name.as_str());
                self.rectangle(&Self::named(&[&series.name, name]), area, &paint);
            }
        }
    }

    /// The areas under lines.
    fn bands(&mut self, group: &Group<'n, 'p>, axes: &[Axis<'n, 'p>], plot: Area) -> Option<()> {
        let (along, up) = (&axes[group.along], &axes[group.up]);
        let Along::Names { count, .. } = along.along else { return None };
        // (On an axis of dates it runs from date to date, in whatever order they are.)
        let mut order: Vec<usize> = (0..group.series.iter().map(|s| s.values.len()).max()?).collect();
        if along.dates.is_some() {
            order.sort_by(|a, b| along.place(*a).total_cmp(&along.place(*b)));
        }
        let blank = |series: &Series| series.values.len() < order.len() || series.values.contains(&None);
        let below = |series: &Series| series.values.iter().flatten().any(|value| *value < 0.0);
        let looked = |series: &Series| series.points.values().any(|point| child(*point, "spPr").is_some());
        // Not known: how it goes on over a number that isn't there; what is a share of numbers below
        // zero; where a piece with a look of its own ends. One place is no area, nor has the axis of
        // powers a foot for one.
        if count < 2
            || order.len() < 2
            || matches!(up.along, Along::Numbers(scale) if scale.log.is_some())
            || self.blanks == "span" && group.series.iter().any(blank)
            || group.stack == Stack::Shares && group.series.iter().any(below)
            || group.series.iter().any(looked)
        {
            return None;
        }
        for (series, spans) in group.series.iter().zip(spans(group, true)) {
            // What isn't there is nothing: the area comes down to its foot.
            let row = |upper: bool| -> Vec<Point> {
                let across = |span: (f64, f64)| match (upper, group.stack) {
                    (true, _) => up.at(span.1),
                    (false, Stack::None) => along.crossing,
                    (false, _) => up.at(span.0),
                };
                let there = order.iter().filter_map(|at| Some((*at, (*spans.get(*at)?)?)));
                there.map(|(at, span)| Self::point(along, plot, along.at(along.place(at)), across(span))).collect()
            };
            let paint = self.paint(&[series.node], self.own_colour(group, series, 0));
            let path = between(&row(true), &row(false), ((plot.x, plot.y), (plot.right(), plot.bottom())));
            if paint.visible() && !path.0.is_empty() {
                self.items.push(Item::Path(Self::named(&[&series.name]), path, Box::new(paint)));
            }
        }
        Some(())
    }

    /// Where a series' numbers are on the plot, `None` for one that isn't there.
    fn spots(group: &Group, axes: &[Axis], plot: Area, nth: usize, spans: &[Option<(f64, f64)>]) -> Vec<Option<Spot>> {
        let (along, up) = (&axes[group.along], &axes[group.up]);
        let across = &group.series[nth].across;
        let one = |(at, span): (usize, &Option<(f64, f64)>)| {
            let x = match along.along {
                _ if group.kind != Kind::Scatter => along.place(at),
                // (Points on an axis of names count those from one.)
                Along::Names { .. } => (*across.get(at)?)? - 1.0,
                Along::Numbers(_) => (*across.get(at)?)?,
            };
            let (a, u) = (Some(along.at(x)).filter(|a| a.is_finite())?, up.at((*span)?.1));
            let near = |share: f64| (-1e-6..=1.0 + 1e-6).contains(&share);
            Some(Spot { at: Self::point(along, plot, a, u), inside: near(a) && near(u) })
        };
        spans.iter().enumerate().map(one).collect()
    }

    /// A series' line and its marks.
    fn lines(&mut self, group: &Group<'n, 'p>, axes: &[Axis<'n, 'p>], plot: Area) {
        let names = self.names(&[group], None);
        // On an axis of dates a line runs from date to date, in whatever order they are.
        let along = &axes[group.along];
        let mut order: Vec<usize> = (0..group.series.iter().map(|s| s.values.len()).max().unwrap_or(0)).collect();
        if along.dates.is_some() {
            order.sort_by(|a, b| along.place(*a).total_cmp(&along.place(*b)));
        }
        for (nth, (series, spans)) in group.series.iter().zip(spans(group, self.zero(group))).enumerate() {
            let spots = Self::spots(group, axes, plot, nth, &spans);
            let own = self.own_colour(group, series, 0);
            let smooth = on(series.node, "smooth") == Some(true);
            let of_series = self.series_line(group, series, own);
            // The way to a number may have a look of its own: dashed for what is only expected.
            let pen = |at: usize| match series.points.get(&at) {
                Some(point) if child(*point, "spPr").is_some_and(|look| child(look, "ln").is_some()) => {
                    self.stroke(&[*point, series.node], own, 2.25)
                }
                _ => of_series.clone(),
            };
            let mut runs: Vec<Vec<(usize, Spot)>> = vec![Vec::new()];
            for at in &order {
                match spots.get(*at).copied().flatten() {
                    Some(spot) => runs.last_mut().into_iter().for_each(|run| run.push((*at, spot))),
                    None if self.blanks == "span" => {}
                    None => runs.push(Vec::new()),
                }
            }
            let mut parts: Vec<(Pen, Path, Point)> = Vec::new();
            for run in &runs {
                let points: Vec<Point> = run.iter().map(|(_, spot)| spot.at).collect();
                let whole = through(&points, smooth && run.iter().all(|(_, spot)| spot.inside));
                let mut first = true;
                for ((two, step), (at, _)) in points.windows(2).zip(whole.0.iter().skip(1)).zip(run.iter().skip(1)) {
                    let Some(pen) = pen(*at) else { continue };
                    let (mut from, mut to, mut step) = (two[0], two[1], *step);
                    if !matches!(step, Step::Curve(..)) {
                        // Past the end of an axis it is cut off.
                        let Some(within) = cut(from, to, plot) else { continue };
                        (from, to) = within;
                        step = Step::Line(to);
                    }
                    match parts.last_mut() {
                        Some((before, path, end)) if !first && *before == pen && *end == from => {
                            path.0.push(step);
                            *end = to;
                        }
                        _ => parts.push((pen, Path(vec![Step::Move(from), step]), to)),
                    }
                    first = false;
                }
            }
            for (pen, path, _) in parts {
                self.items.push(Item::Path(Self::named(&[&series.name]), path, Box::new(pen.paint())));
            }
            for (at, spot) in spots.iter().enumerate() {
                let Some(spot) = spot.filter(|spot| spot.inside) else { continue };
                if let Some(marker) = self.marker(group, series, Some(at), own) {
                    let name = names.get(at).map_or("", |(name, _)| name.as_str());
                    self.marked(&Self::named(&[&series.name, name]), spot.at, &marker);
                }
            }
        }
    }

    /// The labels at a group's numbers.
    fn labels(&mut self, group: &Group<'n, 'p>, axes: &[Axis<'n, 'p>], plot: Area) {
        let names = self.names(&[group], None);
        let (up, along) = (&axes[group.up], &axes[group.along]);
        for (nth, (series, spans)) in group.series.iter().zip(spans(group, false)).enumerate() {
            let spots = Self::spots(group, axes, plot, nth, &spans);
            for (at, span) in spans.iter().enumerate() {
                // They are all made again, smaller.
                if self.crowded && self.less > LABELS[LABELS.len() - 1] {
                    return;
                }
                let (Some(span), Some(Some(value))) = (*span, series.values.get(at)) else { continue };
                let across = series.across.get(at).copied().flatten().filter(|_| group.kind == Kind::Scatter);
                // What a chart of points calls the name is the number across.
                let across = across.map(|x| shown(x / group.unit_across, series.code_across, self.calendar));
                let name = across.as_deref().or_else(|| names.get(at).map(|(name, _)| name.as_str())).unwrap_or("");
                if group.kind == Kind::Bars {
                    if !Self::on_axis(along, at) {
                        continue;
                    }
                    let [a, b, foot, head] = Self::bar(group, axes, at, nth, span);
                    // Outside a bar is away from where it stands, which needn't be at nothing.
                    let below = if group.stack == Stack::None && head != foot {
                        head < foot
                    } else {
                        (span.1 < span.0) != up.turned
                    };
                    let (foot, head) =
                        (Self::point(along, plot, (a + b) / 2.0, foot), Self::point(along, plot, (a + b) / 2.0, head));
                    let way = match (along.flat, below) {
                        (true, false) => (0.0, -1.0),
                        (true, true) => (0.0, 1.0),
                        (false, false) => (1.0, 0.0),
                        (false, true) => (-1.0, 0.0),
                    };
                    let stacked = group.stack != Stack::None;
                    self.label(group, series, at, name, *value, f64::NAN, None, |place, _| match place {
                        "inEnd" => (head, (-way.0, -way.1)),
                        "inBase" => (foot, way),
                        "outEnd" => (head, way),
                        "ctr" => (((foot.0 + head.0) / 2.0, (foot.1 + head.1) / 2.0), (0.0, 0.0)),
                        _ if stacked => (((foot.0 + head.0) / 2.0, (foot.1 + head.1) / 2.0), (0.0, 0.0)),
                        _ => (head, way),
                    });
                    continue;
                }
                let Some(spot) = spots.get(at).copied().flatten().filter(|spot| spot.inside) else { continue };
                if group.kind == Kind::Area {
                    // In the middle of what is there of the area, and all of it over the plot.
                    let foot = if group.stack == Stack::None { along.crossing } else { up.within(span.0) };
                    let middle = Self::point(along, plot, along.at(along.place(at)), (foot + up.within(span.1)) / 2.0);
                    self.label(group, series, at, name, *value, f64::NAN, Some(plot), |_, _| (middle, (0.0, 0.0)));
                    continue;
                }
                self.label(group, series, at, name, *value, f64::NAN, None, |place, _| {
                    let way = match place {
                        "t" => (0.0, -1.0),
                        "b" => (0.0, 1.0),
                        "l" => (-1.0, 0.0),
                        "ctr" => (0.0, 0.0),
                        _ => (1.0, 0.0),
                    };
                    (spot.at, way)
                });
            }
        }
    }

    /// Names the slide, for a chart of a kind, or with something in it, that wasn't seen beside the
    /// original program's own picture of one like it.
    fn ask_to_compare(&mut self) {
        self.cx.flag(t(
            "notices.pptx.compare_chart",
            "a chart was drawn from the file's numbers; compare it with the original",
        ));
    }

    /// Pies and rings. `None` for one whose slices can't be shown as the file says.
    fn pies(&mut self, area: Node<'n, 'p>, groups: &[Group<'n, 'p>], room: Area, taken: Option<Area>) -> Option<()> {
        // (One laid over another, and what a legend says of slices that are all of one colour, are
        // not known.)
        let [group] = groups else { return None };
        let chart = area.parent()?;
        if !group.varied && child(chart, "legend").is_some() {
            return None;
        }
        let ring = group.kind == Kind::Ring;
        let first = if is(group.node, "pie3DChart") {
            // (In 3-D it is turned by the way it is looked at.)
            child(chart, "view3D").map_or(Some(0.0), |view| in_range(view, "rotY", 0.0..=360.0, 0.0))?
        } else {
            in_range(group.node, "firstSliceAng", 0.0..=360.0, 0.0)?
        };
        let hole = if ring { in_range(group.node, "holeSize", 1.0..=90.0, 50.0)? / 100.0 } else { 0.0 };
        // A pie shows its first series only, a ring each around the one before.
        let shown = if ring { &group.series[..] } else { group.series.get(..1)? };
        let rings = shown.iter().map(|series| Self::slices(series, first)).collect::<Option<Vec<_>>>()?;
        // It is smaller by as much as all of its slices are moved out, but not by what one alone is.
        let all_out = shown.first().and_then(|series| number(series.node, "explosion")).unwrap_or(0.0) / 100.0;
        // (Which of several rings the slices would leave isn't known.)
        if rings.iter().flatten().any(|slice| slice.out > 0.0) && shown.len() > 1 {
            return None;
        }
        let placed = manual(area);
        let plot = placed.as_ref().map_or(self.free, |place| place.over(room, self.space));
        let own_plot = placed.as_ref().is_none_or(|place| place.w.is_none() || place.h.is_none());
        // Labels stay beside the title and the legend, or on the chart when the file has a place for
        // the pie. In that place it is as large as there is room for.
        let margin = self.space.w.min(self.space.h) * 0.026;
        let edge = |of_room: f64, of_all: f64| if (of_room - of_all).abs() <= margin { of_all } else { of_room };
        let (left, top) = (edge(room.x, self.space.x), edge(room.y, self.space.y));
        let (right, bottom) = (edge(room.right(), self.space.right()), edge(room.bottom(), self.space.bottom()));
        let beside = Area { x: left, y: top, w: right - left, h: bottom - top };
        let around = if placed.is_some() { self.space } else { beside };
        let filled = placed.is_some_and(|place| place.inner);
        let labelled = shown.iter().any(|series| {
            let all = child(series.node, "dLbls").or_else(|| child(group.node, "dLbls"));
            all.is_some_and(|all| shows_something(all) && !matches!(says(all, "dLblPos"), Some("ctr" | "inEnd")))
        });
        let whole = plot.w.min(plot.h) / 2.0 * if labelled && !filled { own::LABELLED } else { 1.0 };
        let names = self.names(&[group], None);
        let name_of = |at: usize| names.get(at).map_or_else(|| (at + 1).to_string(), |(name, _)| name.clone());
        let (before, made) = (self.items.len(), self.made.clone());
        let mut unlike = true;
        for (part, less) in PIES {
            self.items.truncate(before);
            self.made.clone_from(&made);
            self.labelled.clear();
            self.labelled.extend(taken);
            (self.less, self.crowded, self.outside, self.slid) = (less, false, false, false);
            let radius = whole * if filled || ring { 1.0 } else { part } / (1.0 + all_out);
            // What is behind it is as large as it is, unless the file has a place for it.
            let square = Area::around(plot.middle(), 2.0 * radius * (1.0 + all_out), 2.0 * radius * (1.0 + all_out));
            let plot = if filled { plot } else { square };
            self.own_plot = own_plot.then_some(plot);
            self.boxed("Chart plot background", area, plot);
            let wide = radius * (1.0 - hole) / shown.len() as f64;
            let edges = |nth: usize| {
                let inner = radius * hole + wide * nth as f64;
                if ring { (inner, inner + wide) } else { (0.0, radius) }
            };
            let middle_of = |slice: &Slice| on_circle(plot.middle(), slice.out * radius, slice.half());
            for (nth, (series, slices)) in shown.iter().zip(&rings).enumerate() {
                let (inner, outer) = edges(nth);
                for one in slices.iter().filter(|one| one.share > 0.0) {
                    let chain: Vec<Node> =
                        series.points.get(&one.at).copied().into_iter().chain([series.node]).collect();
                    let paint = self.paint(&chain, self.own_colour(group, series, one.at));
                    if paint.visible() {
                        let name = name_of(one.at);
                        let said = if ring { Self::named(&[&series.name, &name]) } else { Self::named(&[&name]) };
                        let path = slice(middle_of(one), outer, inner, one.from, one.to);
                        self.items.push(Item::Path(said, path, Box::new(paint)));
                    }
                }
            }
            for (nth, (series, slices)) in shown.iter().zip(&rings).enumerate() {
                for one in slices {
                    self.slice_label(group, series, one, &name_of(one.at), middle_of(one), edges(nth), around);
                }
            }
            if !self.crowded && !self.outside {
                unlike = (part, less) != PIES[0] || self.slid;
                break;
            }
        }
        // Flat pies and rings were seen beside pictures of the original program's, and are right. These
        // were not: one in 3-D, a slice of a ring moved out, or its label, the colours of more slices than
        // a theme has when the file leaves them to the program, and labels that had to make way.
        let bare = |series: &Series| {
            let own = |at: usize| series.points.get(&at).is_some_and(|point| child(*point, "spPr").is_some());
            series.values.len() > 6 && child(series.node, "spPr").is_none() && !(0..series.values.len()).all(own)
        };
        let ring_moved = ring
            && (rings.iter().flatten().any(|slice| slice.out > 0.0)
                || shown.iter().any(|series| series.labels.values().any(|own| manual(*own).is_some())));
        if unlike || ring_moved || is(group.node, "pie3DChart") || shown.iter().any(bare) {
            self.ask_to_compare();
        }
        Some(())
    }

    /// The shares of a series, clockwise from an angle in degrees. `None` when its numbers are no
    /// shares of a whole.
    fn slices(series: &Series, first: f64) -> Option<Vec<Slice>> {
        let sizes = series.values.iter().flatten();
        let all: f64 = sizes.clone().sum();
        if !(all > 0.0 && all.is_finite()) || sizes.clone().any(|size| *size < 0.0) {
            return None;
        }
        let of_all = in_range(series.node, "explosion", 0.0..=400.0, 0.0)?;
        let mut angle = first.rem_euclid(360.0).to_radians();
        let mut slices = Vec::new();
        for (at, size) in series.values.iter().enumerate() {
            let Some(value) = *size else { continue };
            let (share, from) = (value / all, angle);
            angle += share * std::f64::consts::TAU;
            let own =
                series.points.get(&at).map_or(Some(of_all), |own| in_range(*own, "explosion", 0.0..=400.0, of_all));
            slices.push(Slice { at, value, share, from, to: angle, out: own? / 100.0 });
        }
        Some(slices)
    }

    /// What a slice says: in it, at its edge or beside it, with a line to it when somebody moved it away.
    #[allow(clippy::too_many_arguments)]
    fn slice_label(
        &mut self,
        group: &Group<'n, 'p>,
        series: &Series<'n, 'p>,
        one: &Slice,
        name: &str,
        middle: Point,
        (inner, outer): (f64, f64),
        around: Area,
    ) {
        let half = one.half();
        let still = |at: Point| (at, (0.0, 0.0));
        let beside = (on_circle(middle, outer, half), (half.sin(), -half.cos()));
        let place = |place: &str, (wide, high): (f64, f64)| {
            // As near its edge as all of it is still inside, up to the corner that is the furthest out.
            let out = (wide * half.sin().abs() + high * half.cos().abs()) / 2.0;
            let aside = out * out - (wide * wide + high * high) / 4.0;
            let far = (outer * outer + aside).max(0.0).sqrt() - out;
            let within = on_circle(middle, far.max(0.0), half);
            let has = |x: f64, y: f64| {
                let (x, y) = (within.0 + x * wide / 2.0 - middle.0, within.1 + y * high / 2.0 - middle.1);
                x.hypot(y) <= outer * 1.001
                    && (x.atan2(-y) - one.from).rem_euclid(std::f64::consts::TAU) <= one.to - one.from
            };
            match place {
                _ if group.kind == Kind::Ring => still(on_circle(middle, (inner + outer) / 2.0, half)),
                "outEnd" => beside,
                "ctr" => still(on_circle(middle, outer / 2.0, half)),
                "inEnd" => still(within),
                _ if far > 0.0
                    && [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)].iter().all(|c| has(c.0, c.1)) =>
                {
                    still(within)
                }
                _ => beside,
            }
        };
        let words = self.label(group, series, one.at, name, one.value, one.share, Some(around), place);
        let Some((words, true)) = words.filter(|_| group.kind == Kind::Pie) else { return };
        let Some(all) = child(series.node, "dLbls").or_else(|| child(group.node, "dLbls")) else { return };
        let from = on_circle(middle, outer, half);
        let to = (from.0.clamp(words.x, words.right()), from.1.clamp(words.y, words.bottom()));
        let away =
            (to.0 - middle.0).hypot(to.1 - middle.1) > outer && (to.0 - from.0).hypot(to.1 - from.1) > 6.0 * self.unit;
        if away && on(all, "showLeaderLines") == Some(true) {
            let look: Vec<Node> = child(all, "leaderLines").into_iter().collect();
            if let Some(pen) = self.stroke(&look, self.faint(), 0.75) {
                self.line("Chart label line", from, to, &pen);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Spot {
    at: Point,
    /// Not past the end of an axis.
    inside: bool,
}

/// A part of a pie or a ring.
struct Slice {
    at: usize,
    value: f64,
    share: f64,
    /// Clockwise from the top.
    from: f64,
    to: f64,
    /// How far it is moved out, in shares of the pie's radius.
    out: f64,
}

impl Slice {
    fn half(&self) -> f64 {
        (self.from + self.to) / 2.0
    }
}

/// The part of a line that is inside an area.
fn cut(from: Point, to: Point, area: Area) -> Option<(Point, Point)> {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let (mut start, mut end) = (0.0_f64, 1.0_f64);
    for (way, room) in
        [(-dx, from.0 - area.x), (dx, area.right() - from.0), (-dy, from.1 - area.y), (dy, area.bottom() - from.1)]
    {
        if way == 0.0 {
            if room < 0.0 {
                return None;
            }
        } else if way < 0.0 {
            start = start.max(room / way);
        } else {
            end = end.min(room / way);
        }
    }
    let at = |share: f64| if share == 1.0 { to } else { (from.0 + dx * share, from.1 + dy * share) };
    (start < end).then(|| (at(start), at(end)))
}

/// From where to where each number of each series reaches: from nothing, or from the top of the
/// one under it. `zero`: a number that isn't there is nothing, and not left out.
fn spans(group: &Group, zero: bool) -> Vec<Vec<Option<(f64, f64)>>> {
    let count = group.series.iter().map(|series| series.values.len()).max().unwrap_or(0);
    let value = |series: &Series, at: usize| series.values.get(at).copied().flatten().or(zero.then_some(0.0));
    if group.stack == Stack::None {
        let one = |series: &Series| (0..count).map(|at| value(series, at).map(|v| (0.0, v))).collect();
        return group.series.iter().map(one).collect();
    }
    let mut found: Vec<Vec<Option<(f64, f64)>>> = vec![Vec::with_capacity(count); group.series.len()];
    for at in 0..count {
        let all: f64 = group.series.iter().filter_map(|series| value(series, at)).map(f64::abs).sum();
        let part = if group.stack == Stack::Shares && all > 0.0 { 1.0 / all } else { 1.0 };
        let (mut above, mut below) = (0.0, 0.0);
        for (series, found) in group.series.iter().zip(&mut found) {
            found.push(value(series, at).map(|v| {
                let v = v * part;
                // Bars below zero hang under it; lines go on from the one before.
                let from = if v < 0.0 && group.kind == Kind::Bars { &mut below } else { &mut above };
                let span = (*from, *from + v);
                *from += v;
                span
            }));
        }
    }
    found
}

impl SlideCx<'_, '_> {
    /// A chart, drawn from its own part with all that is in it. `None` for one of which something
    /// can't be drawn or read; then nothing of it is on the slide.
    ///
    /// `pictured`: the file keeps a picture of it, which is taken where the drawing is hard to read.
    pub(super) fn chart(
        &mut self,
        frame: Node,
        boxed: [f64; 4],
        parts: &Parts,
        place: Place,
        pictured: bool,
    ) -> Option<()> {
        let reader = self.reader;
        let link = frame.descendants().find(|n| is(*n, "chart")).and_then(|chart| r_attr(chart, "id"));
        let path = link.and_then(|id| parts.rels.get(id)).filter(|(kind, _)| kind == "chart").map(|(_, path)| path);
        // (A chart may be drawn upon, but with no chart.)
        let path = path.filter(|_| !self.in_chart)?;
        if !reader.counts.may_draw(0) {
            return None;
        }
        let document = reader.doc(path)?;
        let root = document.root_element();
        let nodes = document.descendants().len();
        if !reader.counts.may_draw(nodes) || nodes > MOST_NODES {
            return None;
        }
        let widest = document.descendants().map(|node| node.children().count()).max().unwrap_or(0);
        if widest > MOST_SIDE_BY_SIDE {
            return None;
        }
        let rels = reader.rels(path);
        let upon = child(root, "userShapes").and_then(|upon| rels.get(r_attr(upon, "id")?));
        let upon = upon.filter(|(kind, _)| kind == "chartUserShapes").map(|(_, path)| path);
        let drawn_on = upon.and_then(|path| Some((path, reader.doc(path)?)));
        let mut letters = shown_words(root, drawn_on.as_ref().map(|(_, on)| on.root_element()));

        // Its own colours, if it keeps those of the file it was made in.
        let kept = related(&rels, "themeOverride").and_then(|path| reader.doc(&path)).map(|theme| read_theme(&theme));
        let kept = kept.filter(|kept| !kept.colors.is_empty()).map(|kept| Theme {
            colors: kept.colors,
            major: if kept.major.is_empty() { self.theme.major.clone() } else { kept.major },
            minor: if kept.minor.is_empty() { self.theme.minor.clone() } else { kept.minor },
            lines: if kept.lines.is_empty() { self.theme.lines.clone() } else { kept.lines },
            path: self.theme.path.clone(),
        });
        let map = match child(root, "clrMapOvr") {
            Some(over) => over.attributes().map(|a| (a.name().to_owned(), a.value().to_owned())).collect(),
            None => self.map.clone(),
        };
        let SlideRect { x, y, w, h } = self.geometry.rect(place.apply(boxed));
        let space = Area { x: f64::from(x), y: f64::from(y), w: f64::from(w), h: f64::from(h) };
        if ![space.x, space.y, space.w, space.h].iter().all(|v| v.is_finite() && v.abs() < 1e6)
            || space.w < 1.0
            || space.h < 1.0
        {
            return None;
        }
        let style = child(root, "AlternateContent")
            .and_then(|two| number(child(two, "Choice")?, "style"))
            .map(|style| style - 100.0)
            .or_else(|| number(root, "style"))
            .filter(|style| (1.0..=48.0).contains(style));
        let mut plot = Plot {
            cx: SlideCx {
                reader,
                geometry: self.geometry,
                save: &mut *self.save,
                theme: kept.as_ref().unwrap_or(self.theme),
                map,
                objects: Vec::new(),
                flags: Vec::new(),
                in_diagram: self.in_diagram,
                diagram_turned: false,
                diagram_words: HashMap::new(),
                in_chart: true,
                words_from: None,
                own_plots: Vec::new(),
                group_fill: None,
                behind: self.behind.clone(),
                behind_from: None,
                as_behind: HashSet::new(),
                unbroken: HashMap::new(),
                steps: Cell::new(self.steps.get()),
                sign_letters: Cell::new(self.sign_letters.get()),
                leaning: HashMap::new(),
                still: HashSet::new(),
                see_through: HashMap::new(),
                cell_look: None,
                table_looks: tables::Looks::new(),
                letters: Letters::new(),
                video_clicks: HashMap::new(),
                clicks: None,
                made: Vec::new(),
                paragraphs: HashMap::new(),
            },
            rels: &rels,
            space,
            unit: f64::from(self.geometry.points(1.0)),
            base: Level::default(),
            calendar: Calendar {
                from_1904: on(root, "date1904") == Some(true),
                english: says(root, "lang").is_none_or(|lang| lang.starts_with("en")),
            },
            style: style.map_or(2, |style| style as usize),
            many: 1,
            items: Vec::new(),
            made: Letters::new(),
            pictured,
            blanks: child(root, "chart").and_then(|chart| says(chart, "dispBlanksAs")).unwrap_or("gap").to_owned(),
            labelled: Vec::new(),
            crowded: false,
            outside: false,
            slid: false,
            less: 1.0,
            own_labels: HashSet::new(),
            unsaid: false,
            own_plot: None,
            free_plot: false,
            free: space,
        };
        plot.base = Level { size: Some(10.0), colour: Some(plot.dark()), ..Level::default() };
        plot.base = plot.look(Some(root), &plot.base);
        plot.lay_out(root)?;
        let Plot { mut cx, items, made, own_labels, own_plot, .. } = plot;
        for label in own_labels.into_iter().filter_map(|label| document.get_node(label)) {
            typed_words(label, &mut letters);
        }
        let outlines = items.iter().filter_map(|item| match item {
            Item::Path(_, path, paint) if closed(path) || paint.look != sp_model::LineLook::default() => {
                Some(path.0.len() + PATH_STEPS)
            }
            Item::Object(object, _) => {
                let paths = object.outline.as_ref()?.paths();
                Some(paths.iter().map(|path| path.steps.len() + PATH_STEPS).sum())
            }
            Item::Path(..) => None,
        });
        if !cx.steps_fit(outlines.sum()) {
            return None;
        }
        // (Curves are drawn in pieces as long as there aren't too many.)
        let curved = items.iter().map(|item| match item {
            Item::Path(_, path, _) if !closed(path) => path.0.len(),
            _ => 0,
        });
        let curved = curved.sum();
        let pieces = (MOST_POINTS * 2).checked_div(curved).unwrap_or(1).clamp(1, 8);
        let mut objects = Vec::new();
        for item in items {
            match item {
                Item::Object(object, still) => objects.push((*object, still)),
                Item::Path(name, path, paint) => {
                    let drawn = outlined(&name, &path, &paint, pieces)?;
                    objects.extend(drawn.into_iter().map(|object| (object, false)));
                }
            }
        }
        objects.into_iter().for_each(|(object, still)| cx.put_shadowed(object, still));
        let of_chart = cx.objects.len();
        if let Some((path, on)) = &drawn_on {
            cx.drawn_upon(on.root_element(), &reader.rels(path), space);
        }
        let SlideCx {
            mut objects,
            flags,
            letters: inside,
            as_behind,
            unbroken,
            steps,
            sign_letters,
            leaning,
            still,
            ..
        } = cx;
        for (letter, count) in inside.into_iter().chain(made) {
            *letters.entry(letter).or_default() += count;
        }
        let mut lost = letters.clone();
        for object in &objects {
            if let ObjectKind::Text { text, .. } = &object.kind {
                count_letters(text, -1, &mut lost);
            }
        }
        if lost.values().any(|missing| *missing > 0) {
            return None;
        }
        // What is known of the objects drawn on it is known by their place, which moves.
        let before = self.objects.len();
        self.own_plots.extend(own_plot.map(|plot| (before + of_chart, base_object("Plot", plot.rect()))));
        self.as_behind.extend(as_behind.into_iter().map(|at| at + before));
        self.unbroken.extend(unbroken.into_iter().map(|(at, wide)| (at + before, wide)));
        self.steps.set(steps.get());
        self.sign_letters.set(sign_letters.get());
        self.leaning.extend(leaning.into_iter().map(|(at, by)| (at + before, by)));
        self.still.extend(still.into_iter().map(|at| at + before));
        for (letter, count) in letters {
            *self.letters.entry(letter).or_default() += count;
        }
        self.objects.append(&mut objects);
        flags.iter().for_each(|flag| self.flag(flag));
        Some(())
    }

    /// Marks the slide when something lies on the plot of a chart the file has no place for: an arrow
    /// at a bar, say. Ours isn't to the hair where the original has it, and what lies there would
    /// point at something else. Called when all of the slide's objects are there.
    pub(super) fn mark_what_lies_on_plots(&mut self) {
        /// Every object is held against the plots of so many charts; past that it isn't looked at.
        const MOST_PLOTS: usize = 64;
        let plots = std::mem::take(&mut self.own_plots);
        let around = |object: &Object| Some(Area::of(object.frame?).turned(f64::from(object.rotation)));
        let lies_on = |(before, plot): &(usize, Object)| {
            let Some(plot) = around(plot) else { return false };
            self.objects.iter().skip(*before).filter_map(around).any(|area| area.meets(plot))
        };
        if plots.len() > MOST_PLOTS || plots.iter().any(lies_on) {
            self.flag(t("notices.pptx.on_chart", "what lies on a chart may be a little beside its place"));
        }
    }

    /// The boxes and lines drawn on a chart, each placed by shares of it.
    fn drawn_upon(&mut self, drawing: Node, rels: &Rels, space: Area) {
        let parts = Parts { rels, default_style: None, master_styles: None, layout: None, master: None };
        let shares = |corner: Node| -> Option<Point> {
            let share = |name| child(corner, name)?.text()?.trim().parse::<f64>().ok().filter(|v| v.abs() <= 10.0);
            Some((share("x")?, share("y")?))
        };
        let g = self.geometry;
        let emu = |(x, y): Point| {
            let (x, y) = (space.x + x * space.w, space.y + y * space.h);
            ((x - g.dx) / g.scale, (y - g.dy) / g.scale)
        };
        for anchor in drawing.children().filter(|n| matches!(n.tag_name().name(), "relSizeAnchor" | "absSizeAnchor")) {
            let Some(from) = child(anchor, "from").and_then(shares).map(emu) else { continue };
            let size = child(anchor, "ext").and_then(|ext| {
                Some((num(ext, "cx")?, num(ext, "cy")?)).filter(|(w, h)| w.is_finite() && h.is_finite())
            });
            let to = child(anchor, "to").and_then(shares).map(emu);
            let Some(to) = to.or_else(|| size.map(|(w, h)| (from.0 + w, from.1 + h))) else { continue };
            for shape in anchor.children().filter(|n| matches!(n.tag_name().name(), "sp" | "pic" | "cxnSp" | "grpSp")) {
                let own = xfrm_of(shape).and_then(box_of);
                let Some([x, y, w, h]) = own.filter(|own| own.iter().all(|v| v.is_finite())) else { continue };
                let times = |long: f64, own: f64| if own > 0.0 { long / own } else { 1.0 };
                let (sx, sy) = (times(to.0 - from.0, w), times(to.1 - from.1, h));
                let place = Place { sx, sy, tx: from.0 - x * sx, ty: from.1 - y * sy };
                self.one_shape(shape, &parts, place, false, 1);
            }
        }
    }

    /// A chart in the newer of two forms of a thing, drawn; else false, and the older form is used.
    pub(super) fn chart_in(&mut self, choice: Node, parts: &Parts, place: Place, pictured: bool) -> bool {
        let mut inside = choice.children().filter(Node::is_element);
        let (Some(frame), None) = (inside.next(), inside.next()) else { return false };
        if !is(frame, "graphicFrame") || hidden(frame) || frame_kind(frame) != "a chart" {
            return false;
        }
        let boxed = child(frame, "xfrm").and_then(box_of);
        boxed.is_some_and(|boxed| self.chart(frame, boxed, parts, place, pictured).is_some())
    }
}
