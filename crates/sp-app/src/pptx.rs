//! `.pptx` files read directly into editable slides: no program is started. A `.pptx` is a zip
//! of XML parts; each slide's text boxes, pictures, backgrounds and simple shapes become
//! objects on a slide, placed and sized by scaling the deck's slide to SoftPresenter's, with
//! what a placeholder leaves unsaid taken from its slide layout and master, and colours and
//! fonts from the theme.
//!
//! The file is not trusted. The zip is read through [`sp_model::bounded_zip`] (bounded sizes
//! and entry counts, overlapping entries refused, a name used only as a key), XML parts are
//! refused when they declare a document type (so no entity is expanded and nothing is fetched),
//! nest too deeply, carry too many attributes or declare too many namespaces, and a picture over [`LARGEST_PICTURE`] is
//! left out. What the whole deck holds is counted as it is read ([`Counts`]), and a deck with more
//! than any presentation ([`MOST`]) is refused whole: no slide is left out unsaid.
//!
//! A text box takes the look most of its letters have, and words whose run differs (bold,
//! italic, underline, strike, size, colour or Latin typeface) keep their own look as spans.
//! A diagram (SmartArt) is a list of words and a way to lay them out, and the file keeps the
//! shapes it was last drawn as: those come in like the slide's own, or, without them, its main
//! points each in a box. A table comes in as a box for each of its cells and its borders as lines
//! ([`tables`]), and a chart is drawn from the numbers its own part keeps ([`charts`]). What can't
//! be mapped (the rarer charts, 3D, sound and OLE objects) is
//! drawn from the picture the file carries for it, when it carries one (as a fallback beside the
//! object), and otherwise left out; either way the slide is marked to check. A video inside the file
//! plays in a box of its own ([`videos`]).
//! So that nothing is lost unsaid, whatever its kind, the letters each slide holds are counted
//! apart from the reading of its shapes ([`count_words`]), and a slide some of whose letters
//! didn't come in is marked too.

mod bent_words;
mod charts;
mod clicks;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::i18n::{t, tf};
use crate::picture_reading::{Bounds, Way, stored_size};
use crate::pptx_outline::forms;
use roxmltree::{Document, Node, NodeId};
use sp_model::bounded_zip::{ZipLimits, ZipRefusal};
use sp_model::{
    Align, Caps, Gradient, GradientKind, ImageFit, ImageMask, MOST_PARAGRAPHS, Object, ObjectKind, OutlineStep,
    ParagraphStyle, Rgba, Scaling, Shadow, Shape, Slide, SlideRect, StrokeLook, TextStyle, VAlign,
};

mod depth;
mod diagrams;
mod drawn;
mod fills;
mod lines;
mod metafiles;
mod objects;
mod overlays;
mod picture_colours;
mod signs;
mod svg;
mod table_styles;
mod tables;
mod videos;
mod word_looks;

pub(crate) use videos::Videos;

use diagrams::{DiagramParts, diagram_words};
use lines::*;

/// The largest `.pptx` read.
pub const LARGEST_FILE: u64 = 512 * 1024 * 1024;
/// The largest picture taken from a deck; a larger one is left out.
pub const LARGEST_PICTURE: usize = 32 * 1024 * 1024;
/// The largest XML part read.
const LARGEST_PART: usize = 16 * 1024 * 1024;
/// How deep an XML part may nest, and how many attributes one element may carry.
const MOST_DEPTH: usize = 64;
const MOST_ATTRIBUTES: usize = 64;
/// The most namespace declarations (`xmlns`) in scope at once in a part, and in a whole part,
/// both counted before parsing (`xml_limits`): the XML reader's time grows steeply with those in
/// scope. A part's root declares a handful, and a slide may declare one more on each shape and
/// each row and column of a table (an extension's own, side by side), so a full slide has
/// hundreds in all while few are ever in scope together.
const MOST_NAMESPACES_IN_SCOPE: usize = 64;
const MOST_NAMESPACES: usize = 4096;
/// Shapes inside shapes (groups) are followed this deep.
const MOST_GROUP_DEPTH: usize = 8;
/// The longest name of a typeface taken, in bytes (Windows allows 31 letters), and of a shape, in
/// letters: every run and every slide that uses one keeps a copy.
const LONGEST_FONT: usize = 256;
const LONGEST_NAME: usize = 256;
/// The longest path of a part, in bytes: a zip holds no longer name.
const LONGEST_PATH: usize = 65_535;
/// The most levels a list style is looked through for: it has ten at most, and an extension.
const MOST_LEVELS: usize = 100;

/// Amounts counted over a whole deck, each slide's anew also when a slide is in the list twice.
#[derive(Clone, Copy, Debug, Default)]
struct Amounts {
    /// The bytes of the parts read, each time one is: a part may be all remark and hold no nodes.
    bytes: usize,
    /// The XML nodes of the parts read, and their attributes.
    nodes: usize,
    /// Those of the parts kept until the deck is read: layouts, masters and themes.
    kept: usize,
    /// The nodes of layouts, masters and list styles looked at again for each shape or slide that
    /// takes something from them.
    again: usize,
    /// Shapes, pictures, lines and groups looked at, those of layouts and masters on each slide
    /// showing them, and the places for cells in tables.
    shapes: usize,
    /// The objects they became.
    objects: usize,
    /// The steps (lines and curves) of the outlines some of those have of their own, as [`steps_of`]
    /// counts them. Past the most the shape is marked and the rest comes in.
    steps: usize,
    /// Runs of letters, each with its look.
    runs: usize,
    /// The bytes of the words and notes, and of the links between parts, each with its whole path.
    text: usize,
    /// Pictures cut to the part a slide shows, each a file of its own; the thousands of pixels
    /// unpacked for them, a picture's anew for each part of it; and the bytes of those files.
    cut: usize,
    unpacked: usize,
    cut_size: usize,
    /// The bytes of the words of tables laid out to see how much room they need, each time they are.
    /// A deck with more isn't refused: its rows keep the heights the file gives them, and how large
    /// their words can be is guessed.
    measured: usize,
    /// What drawing the charts takes: the elements of their parts, and those looked through again for
    /// each number, each time a chart is drawn. A deck with more isn't refused: its further charts
    /// come in as their picture, or are marked.
    charts: usize,
    /// What laying out diagrams takes: the shapes and points looked at, each time one is. A deck with
    /// more isn't refused: its further diagrams come in as boxes.
    laid_out: usize,
}

/// The most a deck may hold, far past any presentation. 300 slides (as many as are read) with 60
/// shapes of five runs and a table of 20 by 20 on every one, and 12 layouts of 30 placeholders,
/// come to some 7 million nodes with their attributes, 100,000 of them kept, 15 million looked at
/// again, 140,000 shapes and cells, 150,000 objects (a box for each cell, and the table's lines) and
/// 210,000 runs. (A layout may be drawn of hundreds of outlines that become nothing here, so far
/// more shapes may be looked at than objects made.) A deck of photos each cut to its box has large
/// files: some 20 MB for one of 12 megapixels, so a few hundred of them have room.
const MOST: Amounts = Amounts {
    bytes: 1024 * 1024 * 1024,
    nodes: 100_000_000,
    kept: 3_000_000,
    again: 200_000_000,
    shapes: 2_000_000,
    objects: 200_000,
    steps: 150_000,
    runs: 1_000_000,
    text: 64 * 1024 * 1024,
    cut: 5_000,
    unpacked: 50_000_000,
    cut_size: 8 * 1024 * 1024 * 1024,
    measured: 5_000_000,
    charts: 40_000_000,
    laid_out: 10_000_000,
};

/// A path of an outline counts as this many steps besides its own: what is written round it is as
/// long. A step is then at most some 66 letters in the song's file (a curve of six numbers of ten
/// letters), and all of a deck's 10 MB of the 16 MiB a song file may be when it is opened.
const PATH_STEPS: usize = 3;

/// The letters of the longest step.
const STEP_LETTERS: usize = 66;

/// The fewest letters a straight line counts as: one to a point in its box is saved as about as many.
/// However short its numbers are, it is drawn each time the slide is. (A curve counts as a longest
/// step whatever its numbers are: it is drawn as many lines.)
const LEAST_LINE_LETTERS: usize = 16;

/// What an outline counts as: its paths, and the steps its letters would be if each were as long as
/// can be. One of straight lines takes a third to a quarter of the room of one of curves. A small one
/// counts all of its steps: the object round it is as long.
fn steps_of(outline: &sp_model::Outline) -> usize {
    let steps = |path: &sp_model::OutlinePath| {
        let curves = path.steps.iter().filter(|step| matches!(step, sp_model::OutlineStep::Curve(..))).count();
        let least = STEP_LETTERS * curves + LEAST_LINE_LETTERS * (path.steps.len() - curves);
        let letters = path.letters().max(least);
        PATH_STEPS + letters.div_ceil(STEP_LETTERS).max(path.steps.len().min(4))
    };
    outline.paths().iter().map(steps).sum()
}

/// The most of these on one slide. They are drawn again each time the slide is, and in each pass of
/// a shadow. And a room's message, of 1 MiB at the most, holds the slide and the one after it.
const MOST_SLIDE_STEPS: usize = 7_000;

/// Working out a formula, against looking at a node.
const FORMULA_NODES: usize = 10;

/// Why a deck stops being read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Halt {
    TooMuch,
    Stopped,
}

/// What the deck being read has held so far, and whether its reading goes on. Once it doesn't,
/// everything that reads returns early, and [`read`] says why.
struct Counts<'a> {
    now: Cell<Amounts>,
    most: Amounts,
    /// True once the reading is to stop.
    stop: &'a dyn Fn() -> bool,
    halted: Cell<Option<Halt>>,
}

impl<'a> Counts<'a> {
    fn new(most: Amounts, stop: &'a dyn Fn() -> bool) -> Counts<'a> {
        Counts { now: Cell::default(), most, stop, halted: Cell::new(None) }
    }

    fn goes_on(&self) -> bool {
        if self.halted.get().is_none() && (self.stop)() {
            self.halted.set(Some(Halt::Stopped));
        }
        self.halted.get().is_none()
    }

    /// Counts `more` of one amount. False when the reading is to end, for that or anything before.
    fn add(&self, amount: fn(&mut Amounts) -> &mut usize, more: usize) -> bool {
        let (mut now, mut most) = (self.now.get(), self.most);
        let count = amount(&mut now);
        *count = count.saturating_add(more);
        let over = *count > *amount(&mut most);
        self.now.set(now);
        if over && self.halted.get().is_none() {
            self.halted.set(Some(Halt::TooMuch));
        }
        self.goes_on()
    }

    /// Counts so many bytes of words that are about to be written, unless the deck may not hold them. It
    /// isn't refused then: what was to be written is left out.
    fn may_write(&self, bytes: usize) -> bool {
        let mut now = self.now.get();
        now.text = now.text.saturating_add(bytes);
        if now.text > self.most.text {
            return false;
        }
        self.now.set(now);
        self.goes_on()
    }

    /// Whether there is still room for so much work on charts.
    fn may_draw(&self, work: usize) -> bool {
        let mut now = self.now.get();
        now.charts = now.charts.saturating_add(work);
        self.now.set(now);
        now.charts <= self.most.charts && self.goes_on()
    }
}

const LIMITS: ZipLimits =
    ZipLimits { file: LARGEST_FILE, entry: 64 * 1024 * 1024, unpacked: 512 * 1024 * 1024, entries: 20_000 };

const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// The same in a file saved as "strict".
const R_NS_STRICT: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships";
const EMU_PER_POINT: f64 = 12_700.0;
/// The distance from one line to the next, as a multiple of the font size, at "single" spacing.
const SINGLE: f64 = 1.2;

/// What reading a deck gave.
#[derive(Debug, Default)]
pub struct Read {
    /// The slides, in order.
    pub slides: Vec<Slide>,
    /// How many slides the deck has: more than came, when it has more than are read.
    pub all: usize,
    /// The slides to check, by number (from 1), and why.
    pub check: Vec<(usize, Vec<String>)>,
}

/// The parts of a package that are read.
struct Package {
    xml: HashMap<String, String>,
    media: HashMap<String, Vec<u8>>,
}

fn wanted(name: &str) -> bool {
    // (A part may be named in other capitals than the links to it.)
    let name = &name.to_ascii_lowercase();
    let Some(rest) = name.strip_prefix("ppt/") else { return false };
    if rest.starts_with("embeddings/") || rest.starts_with("activex/") {
        return false;
    }
    let ending = name.rsplit('.').next().unwrap_or("");
    matches!(ending, "xml" | "rels" | "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "tif" | "tiff" | "svg")
}

fn refusal(name: &str, why: ZipRefusal) -> String {
    match why {
        ZipRefusal::Damaged => tf("notices.pptx.damaged", "{name} is a damaged file.", &[("name", name)]),
        ZipRefusal::Overlap => {
            tf("notices.pptx.overlap", "{name} is a damaged file: its parts overlap.", &[("name", name)])
        }
        ZipRefusal::TooMany => {
            tf("notices.pptx.too_many", "{name} has too many parts in it to be a presentation.", &[("name", name)])
        }
        ZipRefusal::UnpacksTooMuch => tf(
            "notices.pptx.unpacks_too_much",
            "{name} unpacks to more than any presentation, so it wasn't read.",
            &[("name", name)],
        ),
    }
}

fn stopped(name: &str) -> String {
    tf("notices.import.stopped", "Stopped: nothing came in from {name}.", &[("name", name)])
}

/// Whether a file is a presentation locked with a password: an older kind of container, with the
/// locked file in it under a name of its own.
fn has_a_password(bytes: &[u8]) -> bool {
    let name: Vec<u8> = "EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes).collect();
    bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1])
        && bytes.windows(name.len()).any(|at| at == name)
}

/// A part's letters: UTF-8, or UTF-16 when it starts with that mark.
fn letters_of(part: &[u8]) -> String {
    let wide = |unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = part[2..].as_chunks::<2>().0.iter().map(|two| unit(*two)).collect();
        String::from_utf16_lossy(&units)
    };
    match part {
        [0xFF, 0xFE, ..] => wide(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => wide(u16::from_be_bytes),
        _ => String::from_utf8_lossy(part).into_owned(),
    }
}

fn open_package(bytes: &[u8], name: &str, stop: &dyn Fn() -> bool) -> Result<Package, String> {
    if bytes.len() as u64 > LIMITS.file {
        return Err(tf(
            "notices.pptx.too_large",
            "{name} is larger than any presentation, so it wasn't read.",
            &[("name", name)],
        ));
    }
    if has_a_password(bytes) {
        return Err(tf(
            "notices.pptx.password",
            "{name} has a password. Save a copy without one, then import that.",
            &[("name", name)],
        ));
    }
    if !sp_model::bounded_zip::is_zip(bytes) {
        return Err(tf("notices.pptx.not_zip", "{name} isn't a .pptx file (it isn't a zip).", &[("name", name)]));
    }
    let mut package = Package { xml: HashMap::new(), media: HashMap::new() };
    let (mut too_big, mut xml_bytes) = (false, 0);
    let opened = sp_model::bounded_zip::for_each_entry(bytes, &LIMITS, wanted, |entry, read, _| {
        if stop() {
            // Any refusal ends it; that it was stopped is said below.
            return Err(ZipRefusal::Damaged);
        }
        let lower = entry.to_ascii_lowercase();
        if lower.ends_with(".xml") || lower.ends_with(".rels") {
            if read.len() > LARGEST_PART {
                too_big = true;
                return Ok(());
            }
            // (Bytes that are no letters take more room as text than they did.)
            let text = letters_of(&read);
            xml_bytes += text.len() as u64;
            if xml_bytes > LIMITS.unpacked {
                return Err(ZipRefusal::UnpacksTooMuch);
            }
            package.xml.insert(lower, text);
        } else {
            // A picture over the limit is kept as nothing, so the slide using it is named.
            package.media.insert(lower, if read.len() > LARGEST_PICTURE { Vec::new() } else { read });
        }
        Ok(())
    });
    if stop() {
        return Err(stopped(name));
    }
    opened.map_err(|why| refusal(name, why))?;
    if too_big {
        return Err(tf(
            "notices.pptx.part_too_large",
            "{name} has a part larger than any presentation's, so it wasn't read.",
            &[("name", name)],
        ));
    }
    if !package.xml.contains_key("ppt/presentation.xml") {
        return Err(tf(
            "notices.pptx.no_presentation",
            "{name} isn't a .pptx file (it has no presentation in it).",
            &[("name", name)],
        ));
    }
    objects::add_drawings(&mut package, bytes, stop);
    Ok(package)
}

// ---- XML helpers -------------------------------------------------------------------------

type Doc<'p> = Rc<Document<'p>>;

fn is(node: Node, name: &str) -> bool {
    node.is_element() && node.tag_name().name() == name
}

fn child<'a, 'b>(node: Node<'a, 'b>, name: &str) -> Option<Node<'a, 'b>> {
    node.children().find(|c| is(*c, name))
}

fn children<'a, 'b>(node: Node<'a, 'b>, name: &'static str) -> impl Iterator<Item = Node<'a, 'b>> {
    node.children().filter(move |c| is(*c, name))
}

/// The largest number taken: far past any slide's (the widest is some 50 million EMU). A larger
/// one could be none by the time it is on the slide, and the file saved with it be refused.
const LARGEST_NUMBER: f64 = 1e12;

/// A number. A "strict" file writes a share as "50%" and may write a length with its unit.
fn num(node: Node, name: &str) -> Option<f64> {
    let value = node.attribute(name)?.trim();
    // ("NaN" and "inf" are read as numbers too, and are not within this.)
    if let Ok(number) = value.parse::<f64>() {
        return Some(number).filter(|number| number.abs() <= LARGEST_NUMBER);
    }
    let units = [
        ("%", 1_000.0),
        ("mm", 36_000.0),
        ("cm", 360_000.0),
        ("in", 914_400.0),
        ("pt", EMU_PER_POINT),
        ("pc", 12.0 * EMU_PER_POINT),
        ("pi", 12.0 * EMU_PER_POINT),
    ];
    let read = units.iter().find_map(|(unit, size)| Some(value.strip_suffix(unit)?.parse::<f64>().ok()? * size));
    read.filter(|number| number.abs() <= LARGEST_NUMBER)
}

fn flag(node: Node, name: &str) -> Option<bool> {
    node.attribute(name).map(|v| matches!(v, "1" | "true"))
}

fn r_attr<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes().find(|a| a.name() == name && matches!(a.namespace(), Some(R_NS | R_NS_STRICT))).map(|a| a.value())
}

/// How much a part holds: its nodes and their attributes.
fn held(document: &Document) -> usize {
    document.descendants().map(|node| 1 + node.attributes().len()).sum()
}

/// Refuses documents that nest too deeply or carry too many attributes on an element.
fn checked(document: &Document) -> bool {
    let mut depth_of: HashMap<roxmltree::NodeId, usize> = HashMap::new();
    for node in document.descendants() {
        let depth = node.parent().and_then(|p| depth_of.get(&p.id()).copied()).map_or(0, |d| d + 1);
        if depth > MOST_DEPTH || (node.is_element() && node.attributes().len() > MOST_ATTRIBUTES) {
            return false;
        }
        depth_of.insert(node.id(), depth);
    }
    true
}

fn parse(text: &str) -> Option<Document<'_>> {
    if crate::xml_limits::too_many_attributes(text, MOST_ATTRIBUTES)
        || crate::xml_limits::too_many_namespaces(text, MOST_NAMESPACES)
        || crate::xml_limits::too_many_namespaces_in_scope(text, MOST_NAMESPACES_IN_SCOPE)
    {
        return None;
    }
    let options =
        roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: 1_000_000, ..roxmltree::ParsingOptions::default() };
    let document = Document::parse_with_options(text, options).ok()?;
    checked(&document).then_some(document)
}

/// A part's folder.
fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// The part a relationship's target names, from the folder of the part that has it, as a name
/// in the package (never a place on disk). `None` for a target that climbs out of the package.
fn resolve(folder: &str, target: &str) -> Option<String> {
    let mut parts: Vec<&str> =
        if target.starts_with('/') { Vec::new() } else { folder.split('/').filter(|p| !p.is_empty()).collect() };
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    // (Parts are kept by their names in small letters, as a link may write one otherwise.)
    Some(parts.join("/").to_ascii_lowercase())
}

/// A part's relationships: id to (kind's last word, target part).
type Rels = HashMap<String, (String, String)>;

// ---- colour ------------------------------------------------------------------------------

#[derive(Default)]
struct Theme {
    colors: HashMap<String, Rgba>,
    major: String,
    minor: String,
    /// The widths of its lines, in EMU, the thinnest first.
    lines: Vec<f64>,
    /// The part the theme was read from, to look its fill styles up again.
    path: String,
}

struct Colours<'a> {
    theme: &'a Theme,
    map: &'a HashMap<String, String>,
    /// What `phClr` stands for, where a style gives a colour.
    placeholder: Option<Rgba>,
}

fn hex(value: &str) -> Option<Rgba> {
    let value = value.trim().trim_start_matches('#');
    if value.len() != 6 {
        return None;
    }
    let n = u32::from_str_radix(value, 16).ok()?;
    Some(Rgba::rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

fn preset_colour(name: &str) -> Option<Rgba> {
    Some(match name {
        "black" => Rgba::BLACK,
        "white" => Rgba::WHITE,
        "red" => Rgba::rgb(255, 0, 0),
        "green" => Rgba::rgb(0, 128, 0),
        "blue" => Rgba::rgb(0, 0, 255),
        "yellow" => Rgba::rgb(255, 255, 0),
        "gray" | "grey" => Rgba::rgb(128, 128, 128),
        "orange" => Rgba::rgb(255, 165, 0),
        "purple" => Rgba::rgb(128, 0, 128),
        _ => return None,
    })
}

fn to_hsl(c: Rgba) -> (f64, f64, f64) {
    let (r, g, b) = (f64::from(c.r) / 255.0, f64::from(c.g) / 255.0, f64::from(c.b) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    if (max - min).abs() < f64::EPSILON {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if (max - r).abs() < f64::EPSILON {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < f64::EPSILON {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

fn from_hsl(h: f64, s: f64, l: f64, a: u8) -> Rgba {
    let hue = |p: f64, q: f64, mut t: f64| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    let (r, g, b) = if s == 0.0 {
        (l, l, l)
    } else {
        let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
        let p = 2.0 * l - q;
        (hue(p, q, h + 1.0 / 3.0), hue(p, q, h), hue(p, q, h - 1.0 / 3.0))
    };
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgba { r: byte(r), g: byte(g), b: byte(b), a }
}

/// How much light a part of a colour gives, from 0 to 1, and back.
fn to_light(part: u8) -> f64 {
    let part = f64::from(part) / 255.0;
    if part <= 0.040_45 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) }
}

fn from_light(light: f64) -> u8 {
    let light = light.clamp(0.0, 1.0);
    let part = if light <= 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 };
    (part * 255.0).round() as u8
}

impl Colours<'_> {
    /// The colour a colour element (`srgbClr`, `schemeClr`, `sysClr`, `prstClr`) names, with its
    /// changes (luminance, tint, shade, transparency) applied.
    fn of(&self, element: Node) -> Option<Rgba> {
        let value = element.attribute("val").unwrap_or("");
        let mut colour = match element.tag_name().name() {
            "srgbClr" => hex(value)?,
            "sysClr" => element.attribute("lastClr").and_then(hex).or(match value {
                "window" => Some(Rgba::WHITE),
                _ => Some(Rgba::BLACK),
            })?,
            "prstClr" => preset_colour(value)?,
            "schemeClr" => {
                if value == "phClr" {
                    self.placeholder?
                } else {
                    self.named(value)?
                }
            }
            _ => return None,
        };
        for change in element.children().filter(Node::is_element) {
            let v = num(change, "val").unwrap_or(100_000.0) / 100_000.0;
            match change.tag_name().name() {
                "lumMod" | "lumOff" => {
                    let (h, s, l) = to_hsl(colour);
                    let l = if change.tag_name().name() == "lumMod" { l * v } else { l + v };
                    colour = from_hsl(h, s, l.clamp(0.0, 1.0), colour.a);
                }
                "satMod" => {
                    let (h, s, l) = to_hsl(colour);
                    colour = from_hsl(h, (s * v).clamp(0.0, 1.0), l, colour.a);
                }
                "hueOff" | "satOff" => {
                    let (h, s, l) = to_hsl(colour);
                    // (An angle is given in 60,000ths of a degree.)
                    let turn = num(change, "val").unwrap_or(0.0) / 21_600_000.0;
                    let (h, s) = if is(change, "hueOff") { ((h + turn).rem_euclid(1.0), s) } else { (h, s + v) };
                    colour = from_hsl(h, s.clamp(0.0, 1.0), l, colour.a);
                }
                "alpha" => colour.a = (v.clamp(0.0, 1.0) * 255.0).round() as u8,
                // Towards white, or black, as light adds up: not as the numbers of a colour do.
                "tint" => {
                    let mix = |c: u8| from_light(to_light(c) * v + (1.0 - v));
                    colour = Rgba { r: mix(colour.r), g: mix(colour.g), b: mix(colour.b), a: colour.a };
                }
                "shade" => {
                    let mix = |c: u8| from_light(to_light(c) * v);
                    colour = Rgba { r: mix(colour.r), g: mix(colour.g), b: mix(colour.b), a: colour.a };
                }
                _ => {}
            }
        }
        Some(colour)
    }

    /// The theme's colour of this name, as the slide's colour map has it.
    fn named(&self, name: &str) -> Option<Rgba> {
        self.theme.colors.get(self.map.get(name).map_or(name, String::as_str)).copied()
    }

    /// The colour inside a node that holds one (`solidFill`, `fontRef`, `lnRef`…).
    fn inside(&self, holder: Node) -> Option<Rgba> {
        holder.children().filter(Node::is_element).find_map(|c| self.of(c))
    }
}

/// A typeface's name, unless it is longer than any.
fn font_in<'a>(latin: Node<'a, '_>) -> Option<&'a str> {
    latin.attribute("typeface").filter(|name| name.len() <= LONGEST_FONT)
}

fn read_theme(document: &Document) -> Theme {
    let mut theme = Theme::default();
    for node in document.descendants() {
        // (Not one of `extraClrSchemeLst`: older files keep there what could be chosen instead.)
        if is(node, "clrScheme") && !node.parent().is_some_and(|holder| is(holder, "extraClrScheme")) {
            for entry in node.children().filter(Node::is_element) {
                let name = entry.tag_name().name().to_owned();
                let none = Theme::default();
                let colours = Colours { theme: &none, map: &HashMap::new(), placeholder: None };
                if let Some(colour) = colours.inside(entry) {
                    theme.colors.insert(name, colour);
                }
            }
        } else if is(node, "majorFont") {
            theme.major = child(node, "latin").and_then(font_in).unwrap_or("").to_owned();
        } else if is(node, "minorFont") {
            theme.minor = child(node, "latin").and_then(font_in).unwrap_or("").to_owned();
        } else if is(node, "lnStyleLst") {
            let width = |line| tables::amount(line, "w").unwrap_or(9525.0);
            theme.lines = children(node, "ln").take(MOST_LEVELS).map(width).collect();
        }
    }
    theme
}

// ---- fills -------------------------------------------------------------------------------

#[derive(Clone)]
enum Fill {
    None,
    Solid(Rgba),
    Gradient(Rgba, Gradient),
    /// A picture, by its relationship id in the part the fill is in, and how it is shown.
    Picture(String, Shown),
}

/// The longest name a link may have to be followed for a fill: real ones are like "rId12".
const LONGEST_ID: usize = 256;

/// The most lines a diagram's words may have to come in without its drawing.
const MOST_DIAGRAM_LINES: usize = 20_000;

/// How a picture is shown in its box.
#[derive(Clone, Copy)]
struct Shown {
    /// What is cut off at its left, top, right and bottom, as shares of it; below 0, the room it leaves
    /// clear there.
    crop: Option<[f32; 4]>,
    /// From 0 (invisible) to 1 (solid).
    opacity: f32,
    /// How it is repeated over the box, if it is.
    repeated: Option<Repeated>,
    /// What is done to its colours.
    colours: picture_colours::Changes,
}

/// How a picture is repeated over a box (`a:tile`).
#[derive(Clone, Copy)]
struct Repeated {
    /// How large each is, as a share of the picture's own size.
    scale: [f64; 2],
    /// Where the first one stands from the corner or side it starts at, in EMU.
    from: [f64; 2],
    /// That corner or side: 0 is the left or the top, 1 the right or the bottom.
    corner: [f64; 2],
    /// Whether every second one is mirrored, across and down.
    mirrored: [bool; 2],
    /// It isn't repeated: it lies over the whole slide, and the box shows what is behind it.
    over_slide: bool,
}

/// Which way up a picture we change is read: as its camera held it, as one shown unchanged. (A part is
/// cut in the file's own measures; room is left beside it as it shows.)
pub(crate) fn way_of(crop: Option<[f32; 4]>) -> Way {
    if crop.and_then(only_cut).is_some() { Way::Stored } else { Way::Up }
}

fn repeated(tile: Node) -> Repeated {
    let share = |name: &str| (num(tile, name).unwrap_or(100_000.0) / 100_000.0).clamp(0.001, 100.0);
    let across = match tile.attribute("algn").unwrap_or("tl") {
        "t" | "ctr" | "b" => 0.5,
        "tr" | "r" | "br" => 1.0,
        _ => 0.0,
    };
    let down = match tile.attribute("algn").unwrap_or("tl") {
        "l" | "ctr" | "r" => 0.5,
        "bl" | "b" | "br" => 1.0,
        _ => 0.0,
    };
    let flip = tile.attribute("flip").unwrap_or("none");
    Repeated {
        scale: [share("sx"), share("sy")],
        from: [num(tile, "tx").unwrap_or(0.0), num(tile, "ty").unwrap_or(0.0)],
        corner: [across, down],
        mirrored: [matches!(flip, "x" | "xy"), matches!(flip, "y" | "xy")],
        over_slide: false,
    }
}

/// How many dots an inch a picture's file says it has, across and down; 96 when it doesn't.
fn dots_an_inch(bytes: &[u8]) -> [f64; 2] {
    let read = || {
        if bytes.starts_with(b"\x89PNG") {
            // (It stands before the picture's data.)
            let head = &bytes[..bytes.len().min(4096)];
            let at = head.windows(4).position(|name| name == b"pHYs")? + 4;
            let of = |at: usize| Some(f64::from(u32::from_be_bytes(head.get(at..at + 4)?.try_into().ok()?)));
            return (*head.get(at + 8)? == 1).then_some([of(at)? * 0.0254, of(at + 4)? * 0.0254]);
        }
        if bytes.get(6..10) == Some(b"JFIF") {
            let of = |at: usize| Some(f64::from(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?)));
            let unit = match bytes.get(13)? {
                1 => 1.0,
                2 => 2.54,
                _ => return None,
            };
            return Some([of(14)? * unit, of(16)? * unit]);
        }
        None
    };
    read().filter(|dots| dots.iter().all(|dots| (10.0..=10_000.0).contains(dots))).unwrap_or([96.0, 96.0])
}

/// The widest and highest a box may be, in dots, to have a picture repeated over it.
const WIDEST_REPEATED: f32 = 4096.0;

/// A picture repeated over a box of so many dots, each `tile` large and the first at `from`.
fn repeat(
    picture: image::RgbaImage,
    [wide, high]: [u32; 2],
    tile: [f64; 2],
    from: [f64; 2],
    mirrored: [bool; 2],
) -> image::RgbaImage {
    // Made smaller first where the tile is, never larger: enlarged, a small file could fill the
    // memory. (To a thousandth at most, as far as the sums of `thumbnail` reach.)
    let own = [picture.width(), picture.height()];
    let less = |side: usize| own[side].min((tile[side].ceil().min(1e9) as u32).max(own[side].div_ceil(1_000)));
    let whole = [less(0), less(1)];
    // Each colour is weighed by how solid it is, or the hidden black of clear dots would show.
    let mut picture = picture;
    let clear = picture.pixels().any(|dot| dot[3] < 255);
    if clear {
        for dot in picture.pixels_mut() {
            let solid = u16::from(dot[3]);
            dot.0 = std::array::from_fn(|at| if at == 3 { dot[3] } else { (u16::from(dot[at]) * solid / 255) as u8 });
        }
    }
    let one = if whole == own { picture } else { image::imageops::thumbnail(&picture, whole[0], whole[1]) };
    // The two dots each place lies between, and how far it is to the second.
    let along = |at: u32, side: usize| {
        let place = (f64::from(at) + 0.5 - from[side]) / tile[side];
        let inside = place - place.floor();
        let back = mirrored[side] && place.floor().rem_euclid(2.0) == 1.0;
        let inside = if back { 1.0 - inside } else { inside };
        let dot = (inside * f64::from(whole[side]) - 0.5).clamp(0.0, f64::from(whole[side] - 1));
        (dot as u32, (dot as u32 + 1).min(whole[side] - 1), dot.fract() as f32)
    };
    let columns: Vec<_> = (0..wide).map(|x| along(x, 0)).collect();
    let rows: Vec<_> = (0..high).map(|y| along(y, 1)).collect();
    // (Written out dot by dot: it is done two million times for a whole slide.)
    let dots = one.as_raw();
    let mut all = Vec::with_capacity(wide as usize * high as usize * 4);
    for &(top, bottom, down) in &rows {
        let (top, bottom) = (top as usize * whole[0] as usize, bottom as usize * whole[0] as usize);
        for &(left, right, over) in &columns {
            let (left, right) = (left as usize, right as usize);
            let mut mixed = [0.0_f32; 4];
            for (part, mixed) in mixed.iter_mut().enumerate() {
                let at = |place: usize| f32::from(dots[place * 4 + part]);
                let above = at(top + left) + (at(top + right) - at(top + left)) * over;
                let below = at(bottom + left) + (at(bottom + right) - at(bottom + left)) * over;
                *mixed = above + (below - above) * down;
            }
            if clear && mixed[3] > 0.0 {
                let weight = 255.0 / mixed[3];
                for colour in &mut mixed[..3] {
                    *colour *= weight;
                }
            }
            all.extend(mixed.map(|part| part.round() as u8));
        }
    }
    image::RgbaImage::from_raw(wide, high, all).unwrap_or_default()
}

/// A shape's words, read.
struct Words {
    object: Object,
    /// Their shadow falls one way whatever the box does.
    still: bool,
    /// Their lines don't break where the box ends.
    unbroken: bool,
    /// Which paragraph of the file each line is of.
    line_of: Vec<usize>,
}

/// Whether an object in this place shows beyond the edge, with its line, its shadow and what its outline has
/// outside its box.
fn reaches_over(object: &Object, placed: SlideRect, edge: SlideRect) -> bool {
    let (mut first, mut last) = ([0.0_f32; 2], [1.0_f32; 2]);
    for step in object.outline.iter().flat_map(|outline| outline.paths()).flat_map(|path| &path.steps) {
        let points = match *step {
            OutlineStep::Move(at) | OutlineStep::Line(at) => [at; 3],
            OutlineStep::Curve(by, then, at) => [by, then, at],
            OutlineStep::Close => continue,
        };
        for (at, side) in points.into_iter().flat_map(|at| [(at[0], 0), (at[1], 1)]) {
            (first[side], last[side]) = (first[side].min(at), last[side].max(at));
        }
    }
    let (down, across) = object.rotation.to_radians().sin_cos();
    let more = object.stroke.map_or(0.0, |line| line.width / 2.0);
    let shade = object.shadow.map_or(0.0, |shadow| shadow.offset.abs() + shadow.blur.max(0.0) * 1.5);
    // (Less than half of one of our dots over it is none.)
    let room = more.max(shade) - 0.5;
    [first, [last[0], first[1]], last, [first[0], last[1]]].into_iter().any(|[x, y]| {
        // (Mirrored about its middle, before it is turned.)
        let x = (x - 0.5) * placed.w * if object.flip_h { -1.0 } else { 1.0 };
        let y = (y - 0.5) * placed.h * if object.flip_v { -1.0 } else { 1.0 };
        let at = [
            placed.x + placed.w / 2.0 + x * across - y * down - edge.x,
            placed.y + placed.h / 2.0 + x * down + y * across - edge.y,
        ];
        at[0] < room || at[1] < room || at[0] > edge.w - room || at[1] > edge.h - room
    })
}

/// Makes a box wide enough for the lines the file doesn't break, from the side its words stand at
/// and along the way they run; at the slide's edge they break after all, to stay readable.
fn widen(object: &mut Object, wide: f32) {
    let ObjectKind::Text { style, .. } = &object.kind else { return };
    let align = style.align;
    let Some(frame) = &mut object.frame else { return };
    let whole = sp_model::WHOLE_SLIDE;
    let (down, across) = object.rotation.to_radians().sin_cos();
    let (x, y) = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
    // How far it is from the box's end to the slide's edge, on the way the words run.
    let room = |across: f32, down: f32| {
        let until = |from: f32, way: f32, first: f32, last: f32| match way {
            way if way > 1e-4 => (last - from) / way,
            way if way < -1e-4 => (first - from) / way,
            _ => f32::INFINITY,
        };
        let edge = until(x, across, whole.x, whole.x + whole.w).min(until(y, down, whole.y, whole.y + whole.h));
        (edge - frame.w / 2.0).max(0.0)
    };
    let (before, after) = (room(-across, -down), room(across, down));
    let more = (wide - frame.w).max(0.0);
    let (before, after) = match align {
        Some(Align::Center) => {
            let each = (more / 2.0).min(before).min(after);
            (each, each)
        }
        Some(Align::Right) => (more.min(before), 0.0),
        _ => (0.0, more.min(after)),
    };
    let along = (after - before) / 2.0;
    frame.w += before + after;
    frame.x = x + along * across - frame.w / 2.0;
    frame.y += along * down;
}

/// All of a picture, as it is.
const WHOLE: Shown = Shown { crop: None, opacity: 1.0, repeated: None, colours: [None; 5] };

/// How a `blipFill` shows its picture.
fn shown(fill: Node, colours: &Colours) -> Shown {
    let repeated = child(fill, "tile").map(repeated);
    let faint = child(fill, "blip").and_then(|blip| child(blip, "alphaModFix")).and_then(|a| num(a, "amt"));
    Shown {
        crop: crop_of(fill).and_then(|crop| if repeated.is_some() { only_cut(crop) } else { Some(crop) }),
        opacity: faint.map_or(1.0, |amount| (amount / 100_000.0).clamp(0.0, 1.0) as f32),
        repeated,
        colours: picture_colours::changes(child(fill, "blip"), colours),
    }
}

/// Less room than this share of a picture beside it isn't left: decks have such slips, and it would only
/// make the picture's file large.
const LEAST_ROOM: f64 = 0.003;

/// The part of a picture that shows, if not all of it: what `srcRect` cuts off, and what a
/// `fillRect` larger than the box puts outside it. Where the picture fills only part of its box (the one
/// below 0, or the other above it), the side is below 0.
fn crop_of(fill: Node) -> Option<[f32; 4]> {
    let share = |cut: Option<Node>, name: &str| cut.and_then(|cut| num(cut, name)).unwrap_or(0.0) / 100_000.0;
    let cut = child(fill, "srcRect");
    let placed = child(fill, "stretch").and_then(|stretch| child(stretch, "fillRect"));
    let sides = ["l", "t", "r", "b"];
    let cuts = sides.map(|side| share(cut, side).clamp(-100.0, 1.0));
    let out = sides.map(|side| (-share(placed, side)).clamp(-1.0, 100.0));
    // (One cut at a side and then drawn in from it would show there what was cut: it reaches the side.)
    let out: [f64; 4] = std::array::from_fn(|at| if cuts[at] > 0.0 { out[at].max(0.0) } else { out[at] });
    let within = |[l, t, r, b]: [f64; 4], [out_l, out_t, out_r, out_b]: [f64; 4]| {
        let (across, down) = (1.0 + out_l + out_r, 1.0 + out_t + out_b);
        if across < 0.01 || down < 0.01 {
            return None;
        }
        let (wide, high) = ((1.0 - l - r) / across, (1.0 - t - b) / down);
        let c = [l + wide * out_l, t + high * out_t, r + wide * out_r, b + high * out_b];
        let c = c.map(|side| if side > -LEAST_ROOM { side.max(0.0) } else { side });
        (c[0].max(0.0) + c[2].max(0.0) < 1.0 && c[1].max(0.0) + c[3].max(0.0) < 1.0).then(|| c.map(|side| side as f32))
    };
    let reaching = |sides: [f64; 4]| sides.map(|side| side.max(0.0));
    let c = within(cuts, out).or_else(|| within(reaching(cuts), reaching(out)))?;
    c.iter().any(|side| *side != 0.0).then_some(c)
}

/// What is cut off a picture, without the room it leaves.
fn only_cut(crop: [f32; 4]) -> Option<[f32; 4]> {
    let crop = crop.map(|side| side.max(0.0));
    crop.iter().any(|side| *side > 0.0).then_some(crop)
}

/// Whether a picture leaves part of its box clear.
fn leaves_room(crop: Option<[f32; 4]>) -> bool {
    crop.is_some_and(|crop| crop.iter().any(|side| *side < 0.0))
}

fn read_fill(holder: Node, colours: &Colours) -> Option<Fill> {
    holder.children().filter(Node::is_element).find_map(|element| read_fill_element(element, colours))
}

/// The fill one element is (`noFill`, `solidFill`, `gradFill`, `blipFill`, `pattFill`), if it is one.
fn read_fill_element(element: Node, colours: &Colours) -> Option<Fill> {
    match element.tag_name().name() {
        "noFill" => Some(Fill::None),
        "solidFill" => Some(colours.inside(element).map_or(Fill::None, Fill::Solid)),
        "pattFill" => Some(child(element, "fgClr").and_then(|c| colours.inside(c)).map_or(Fill::None, Fill::Solid)),
        "gradFill" => Some(fills::gradient(element, colours)),
        // (A picture kept in another form only, which isn't read, has no id here.)
        "blipFill" => {
            // (Kept for each shape of a group it fills, so one longer than any real one is none.)
            let id = child(element, "blip").and_then(svg::picture_id).filter(|id| id.len() <= LONGEST_ID);
            let id = id.unwrap_or("");
            Some(Fill::Picture(id.to_owned(), shown(element, colours)))
        }
        _ => None,
    }
}

// ---- text styles -------------------------------------------------------------------------

#[derive(Clone, Default)]
struct Level {
    align: Option<Align>,
    /// Line spacing: a multiple of the font size when `.0` is true, else points.
    line: Option<(bool, f64)>,
    before: Option<(bool, f64)>,
    after: Option<(bool, f64)>,
    bullet: Option<Bullet>,
    /// The sign it has as its dot, and the typeface that sign is meant in.
    sign: Option<String>,
    sign_font: Option<String>,
    /// The picture it has as its dot: the id its part names it by, with which part that is; and the
    /// picture, once the paragraph is read.
    sign_blip: Option<(String, PartId)>,
    sign_picture: Option<sp_model::MarkPicture>,
    /// The colour of its dot or number, and how large that is, where the words' own aren't taken.
    sign_colour: Option<Rgba>,
    sign_size: Option<SignSize>,
    /// How the first of its numbers is written, if not as "1.", and which number that is.
    count: Count,
    /// How far in its words start, and how much further its first row does, in EMU.
    margin: Option<f64>,
    first_row: Option<f64>,
    size: Option<f64>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    colour: Option<Rgba>,
    font: Option<String>,
    /// (`Some(None)`: as they are typed.)
    caps: Option<Option<sp_model::Capitals>>,
    /// How far the letters are raised, or lowered, as a share of their size.
    raised: Option<f32>,
    /// The colour behind the words.
    highlight: Option<Rgba>,
    /// Room between letters, in points.
    apart: Option<f64>,
    /// The line around the letters, if any: its width in EMU and its colour.
    outline: Option<Option<(f64, Rgba)>>,
    shadow: Option<Option<Cast>>,
    /// What `colour` runs to, for words in a gradient.
    gradient: Option<Gradient>,
    /// The colour words that are a link would have without it: the mark of a line that starts with them
    /// has it.
    unlinked: Option<Rgba>,
}

/// The longest a shadow falls and blurs, the widest line around letters and the least and most
/// room between them: what can be set by hand here.
const MOST_SHADOW: f32 = 200.0;
const WIDEST_OUTLINE: f32 = 60.0;
const ROOM_BETWEEN: std::ops::RangeInclusive<f32> = -50.0..=200.0;

/// A shadow as a file gives it, its lengths in EMU.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cast {
    colour: Rgba,
    /// Clockwise from the right, in degrees.
    turn: f64,
    away: f64,
    blur: f64,
    /// It falls the same way however the shape is turned.
    still: bool,
}

/// What an effect list (`effectLst`) casts: `None` when there is no such list, and
/// `Some(None)` for one without a shadow, which takes away what was inherited.
fn cast_of(holder: Node, colours: &Colours) -> Option<Option<Cast>> {
    let list = child(holder, "effectLst")?;
    Some(child(list, "outerShdw").and_then(|shadow| {
        let of = |name: &str| num(shadow, name).unwrap_or(0.0);
        let colour = colours.inside(shadow)?;
        let (turn, away) = ((of("dir") / 60_000.0).rem_euclid(360.0), of("dist").max(0.0));
        // (One pressed flat or slanted along the floor is a shape we don't draw.)
        let whole = |name: &str| num(shadow, name).is_none_or(|share| (50_000.0..=150_000.0).contains(&share));
        if !whole("sx") || !whole("sy") || of("kx") != 0.0 || of("ky") != 0.0 {
            return None;
        }
        let still = flag(shadow, "rotWithShape") == Some(false);
        Some(Cast { colour, turn, away, blur: of("blurRad").max(0.0), still })
    }))
}

/// Which part a node is of, told by where its document lies while that is held.
type PartId = *const ();

fn part_id(document: &Document) -> PartId {
    std::ptr::from_ref(document).cast()
}

#[derive(Clone, Copy, PartialEq)]
enum Bullet {
    None,
    Dots,
    Numbers,
}

fn spacing(node: Node) -> Option<(bool, f64)> {
    let inner = node.children().find(Node::is_element)?;
    let v = num(inner, "val")?;
    match inner.tag_name().name() {
        "spcPct" => Some((true, v / 100_000.0)),
        "spcPts" => Some((false, v / 100.0)),
        _ => None,
    }
}

impl Level {
    /// Puts on top what a table's style says of the words in a cell.
    fn follow(&mut self, table: &Level) {
        self.bold = table.bold.or(self.bold);
        self.italic = table.italic.or(self.italic);
        if table.colour.is_some() {
            (self.colour, self.gradient) = (table.colour, None);
        }
        self.font = table.font.clone().or(self.font.take());
    }

    /// Puts on top what a paragraph-properties element (`pPr`, `lvl1pPr`) says, and the run
    /// settings in its `defRPr`.
    fn overlay_paragraph(&mut self, node: Node, colours: &Colours, theme: &Theme) {
        if let Some(a) = node.attribute("algn") {
            self.align = match a {
                "l" => Some(Align::Left),
                "ctr" => Some(Align::Center),
                "r" => Some(Align::Right),
                "just" | "dist" | "justLow" => Some(Align::Justify),
                _ => self.align,
            };
        }
        self.margin = num(node, "marL").or(self.margin);
        self.first_row = num(node, "indent").or(self.first_row);
        for element in node.children().filter(Node::is_element) {
            match element.tag_name().name() {
                "lnSpc" => self.line = spacing(element).or(self.line),
                "spcBef" => self.before = spacing(element).or(self.before),
                "spcAft" => self.after = spacing(element).or(self.after),
                "buNone" => self.bullet = Some(Bullet::None),
                "buChar" => {
                    let sign = element.attribute("char").unwrap_or("\u{2022}");
                    // (A blank is no sign that shows.)
                    self.bullet = Some(if sign.trim().is_empty() { Bullet::None } else { Bullet::Dots });
                    self.sign = Some(sign.chars().take(1).collect());
                    self.sign_blip = None;
                }
                "buBlip" => {
                    (self.bullet, self.sign) = (Some(Bullet::Dots), None);
                    // (One that names none is one that can't be read.)
                    let id = child(element, "blip").and_then(svg::picture_id);
                    let id = id.filter(|id| id.len() <= LONGEST_ID).unwrap_or_default();
                    self.sign_blip = Some((id.to_owned(), part_id(node.document())));
                }
                "buFont" => {
                    let named = element.attribute("typeface").filter(|name| name.len() <= LONGEST_FONT);
                    self.sign_font = named.map(str::to_owned);
                }
                "buFontTx" => self.sign_font = None,
                "buClr" => self.sign_colour = colours.inside(element).or(self.sign_colour),
                "buClrTx" => self.sign_colour = None,
                "buSzPct" => {
                    self.sign_size =
                        num(element, "val").map(|share| SignSize::Share(share / 100_000.0)).or(self.sign_size)
                }
                "buSzPts" => {
                    self.sign_size =
                        num(element, "val").map(|points| SignSize::Points(points / 100.0)).or(self.sign_size)
                }
                "buSzTx" => self.sign_size = None,
                "buAutoNum" => {
                    self.bullet = Some(Bullet::Numbers);
                    let first = num(element, "startAt").unwrap_or(1.0).clamp(1.0, 32_767.0) as u32;
                    self.count = (first_number(element.attribute("type").unwrap_or_default()), first);
                }
                "defRPr" => self.overlay_run(element, colours, theme),
                _ => {}
            }
        }
    }

    /// Puts on top what a run-properties element (`rPr`, `defRPr`) says.
    fn overlay_run(&mut self, node: Node, colours: &Colours, theme: &Theme) {
        if let Some(sz) = num(node, "sz") {
            // (From 1 to 4,000 points, as the format has it.)
            self.size = Some(sz.clamp(100.0, 400_000.0) / 100.0);
        }
        self.bold = flag(node, "b").or(self.bold);
        self.italic = flag(node, "i").or(self.italic);
        if let Some(u) = node.attribute("u") {
            self.underline = Some(u != "none");
        }
        if let Some(s) = node.attribute("strike") {
            self.strike = Some(s != "noStrike");
        }
        if let Some(c) = node.attribute("cap") {
            self.caps = Some(match c {
                "all" => Some(sp_model::Capitals::All),
                "small" => Some(sp_model::Capitals::Small),
                _ => None,
            });
        }
        self.raised = num(node, "baseline").map(|share| (share / 100_000.0).clamp(-1.0, 1.0) as f32).or(self.raised);
        self.apart = num(node, "spc").map(|hundredths| hundredths / 100.0).or(self.apart);
        self.shadow = cast_of(node, colours).or(self.shadow);
        for element in node.children().filter(Node::is_element) {
            match element.tag_name().name() {
                "solidFill" => {
                    self.colour = colours.inside(element).or(self.colour);
                    self.gradient = None;
                }
                "gradFill" => match read_fill_element(element, colours) {
                    Some(Fill::Gradient(from, to)) => (self.colour, self.gradient) = (Some(from), Some(to)),
                    Some(Fill::Solid(colour)) => (self.colour, self.gradient) = (Some(colour), None),
                    _ => {}
                },
                "ln" => {
                    let width = num(element, "w").unwrap_or(9525.0);
                    self.outline = Some(match read_fill(element, colours) {
                        Some(Fill::Solid(colour) | Fill::Gradient(colour, _)) => Some((width, colour)),
                        _ => None,
                    });
                }
                "highlight" => self.highlight = colours.inside(element).or(self.highlight),
                "latin" => {
                    self.font = match font_in(element) {
                        Some("+mj-lt") => Some(theme.major.clone()),
                        Some("+mn-lt") => Some(theme.minor.clone()),
                        Some(name) if !name.is_empty() => Some(name.to_owned()),
                        _ => self.font.take(),
                    };
                }
                _ => {}
            }
        }
        self.follow_link(node, colours);
    }
}

/// Whether a shape's own style names one of the theme's fills or lines (`fillRef`, `lnRef`); number 0 is
/// none of them.
fn style_says(shape: Node, reference: &str) -> bool {
    let named = child(shape, "style").and_then(|style| num(child(style, reference)?, "idx"));
    named.is_some_and(|idx| idx > 0.0)
}

/// What says how a shape's line looks: its own, or that of the layout's or master's shape it follows, but
/// for one whose own style names a line.
fn line_of<'a, 'b>(chain: &[Node<'a, 'b>]) -> Option<Node<'a, 'b>> {
    let last = if chain.first().is_some_and(|own| style_says(*own, "lnRef")) { 1 } else { chain.len() };
    chain[..last].iter().find_map(|n| child(child(*n, "spPr")?, "ln"))
}

/// The settings for paragraphs at a level (0 is the first), from containers of `lvlNpPr`
/// elements (a list style, a master's title or body style), the first the weakest, on top of `found`.
fn level_from(mut found: Level, containers: &[Node], level: usize, colours: &Colours, theme: &Theme) -> Level {
    let name = format!("lvl{}pPr", level + 1);
    for container in containers {
        if let Some(at) = container.children().take(MOST_LEVELS).find(|node| is(*node, &name)) {
            found.overlay_paragraph(at, colours, theme);
        }
    }
    found
}

// ---- reading -----------------------------------------------------------------------------

struct Reader<'p> {
    package: &'p Package,
    /// The file itself, for what is read of it only when a slide asks.
    zip: &'p [u8],
    counts: &'p Counts<'p>,
    /// Parts that can't be read, so that one many slides name is tried once.
    unread: RefCell<HashSet<String>>,
    /// The themes' parts, and the layouts and masters: read once and kept, as many slides use
    /// each. A slide's own parts are let go with the slide.
    themes: RefCell<HashMap<String, Option<Doc<'p>>>>,
    bases: RefCell<HashMap<String, Rc<Base<'p>>>>,
    /// Pictures already kept, by part name and crop, so one used on every slide is kept once.
    pictures: RefCell<HashMap<String, Crops>>,
    /// Whether a picture has clear dots, by part name, where its dots were looked at.
    clear: RefCell<HashMap<String, bool>>,
    /// Those repeated over a box, each kept as one picture.
    repeated: RefCell<HashMap<RepeatedKey, Option<Kept>>>,
    tables: tables::Kept<'p>,
    /// The pictures older drawings name, by the drawing's part.
    drawings: RefCell<HashMap<String, Rc<objects::Drawing>>>,
    /// The pictures that stand before lines, by the picture's part.
    signs: RefCell<HashMap<String, Option<sp_model::MarkPicture>>>,
    made: RefCell<drawn::Pictures>,
    /// The file's zip, opened once a slide asks for a part that wasn't read with the others.
    parts: RefCell<Option<metafiles::Parts<'p>>>,
    /// The videos in the file, where they are to come in.
    videos: Option<&'p Videos<'p>>,
}

impl<'p> Reader<'p> {
    fn new(package: &'p Package, counts: &'p Counts<'p>) -> Reader<'p> {
        Reader {
            package,
            zip: &[],
            counts,
            unread: RefCell::default(),
            themes: RefCell::default(),
            bases: RefCell::default(),
            pictures: RefCell::default(),
            clear: RefCell::default(),
            repeated: RefCell::default(),
            tables: tables::Kept::default(),
            drawings: RefCell::default(),
            signs: RefCell::default(),
            made: RefCell::default(),
            parts: RefCell::default(),
            videos: None,
        }
    }

    /// Whether any dot of a picture is clear, by looking at them all: many programs save a picture that
    /// has none as one that could. (One that can't be looked at is taken to have none.)
    fn shows_clear_dots(&self, path: &str) -> bool {
        if let Some(known) = self.clear.borrow().get(path) {
            return *known;
        }
        let bounds = Bounds { pixels: crate::deck::MOST_PIXELS, ..Bounds::default() };
        let look = || {
            let (bytes, _) = self.media(path)?;
            let (wide, high) = stored_size(std::io::Cursor::new(&*bytes), &bounds).ok()?;
            let dots = (wide as usize * high as usize).div_ceil(1_000);
            if !self.counts.add(|now| &mut now.unpacked, dots) {
                return None;
            }
            let picture =
                crate::picture_reading::pixels(std::io::Cursor::new(&*bytes), 0, way_of(None), &bounds).ok()?;
            Some(picture.color().has_alpha() && picture.into_rgba8().pixels().any(|dot| dot[3] < 255))
        };
        let clear = look().unwrap_or(false);
        self.clear.borrow_mut().insert(path.to_owned(), clear);
        clear
    }

    /// A part, read and counted; not kept.
    fn doc(&self, path: &str) -> Option<Doc<'p>> {
        let text = self.package.xml.get(path)?;
        if !self.counts.goes_on() || self.unread.borrow().contains(path) {
            return None;
        }
        if !self.counts.add(|now| &mut now.bytes, text.len()) {
            return None;
        }
        let Some(document) = parse(text) else {
            self.unread.borrow_mut().insert(path.to_owned());
            return None;
        };
        self.counts.add(|now| &mut now.nodes, held(&document)).then(|| Rc::new(document))
    }

    /// The same, for a part that is kept.
    fn doc_to_keep(&self, path: &str) -> Option<Doc<'p>> {
        self.doc(path).filter(|document| self.counts.add(|now| &mut now.kept, held(document)))
    }

    fn theme(&self, path: &str) -> Option<Doc<'p>> {
        if let Some(found) = self.themes.borrow().get(path) {
            return found.clone();
        }
        let made = self.doc_to_keep(path);
        self.themes.borrow_mut().insert(path.to_owned(), made.clone());
        made
    }

    fn base(&self, path: &str, is_master: bool) -> Rc<Base<'p>> {
        if let Some(found) = self.bases.borrow().get(path) {
            return found.clone();
        }
        let rels = self.rels(path);
        let made = Rc::new(match self.doc_to_keep(path) {
            Some(document) => Base::of(document, rels, is_master),
            // A layout that can't be read still says which master it has, and that its theme.
            None => Base { rels, shows_master: true, ..Base::default() },
        });
        self.bases.borrow_mut().insert(path.to_owned(), made.clone());
        made
    }

    fn rels(&self, part: &str) -> Rels {
        let rels_path = format!("{}/_rels/{}.rels", folder_of(part), part.rsplit('/').next().unwrap_or(part));
        let rels_path = rels_path.trim_start_matches('/').to_owned();
        let Some(document) = self.doc(&rels_path) else { return Rels::new() };
        let mut rels = Rels::new();
        for rel in document.descendants().filter(|n| is(*n, "Relationship")) {
            if rel.attribute("TargetMode") == Some("External") {
                continue;
            }
            let (Some(id), Some(target)) = (rel.attribute("Id"), rel.attribute("Target")) else { continue };
            let kind = rel.attribute("Type").and_then(|t| t.rsplit('/').next()).unwrap_or("").to_owned();
            if let Some(path) = resolve(folder_of(part), target).filter(|path| path.len() <= LONGEST_PATH) {
                if !self.counts.add(|now| &mut now.text, path.len()) {
                    break;
                }
                rels.insert(id.to_owned(), (kind, path));
            }
        }
        rels
    }
}

/// The part a relationship of this kind points at.
fn related(rels: &Rels, kind: &str) -> Option<String> {
    rels.values().find(|(k, _)| k == kind).map(|(_, path)| path.clone())
}

/// How the deck's slide sits on SoftPresenter's: scaled the same both ways, centred.
#[derive(Clone, Copy)]
struct Geometry {
    /// Slide units per EMU.
    scale: f64,
    dx: f64,
    dy: f64,
}

impl Geometry {
    fn new(cx: f64, cy: f64) -> Geometry {
        let (w, h) = (f64::from(sp_model::SLIDE_WIDTH), f64::from(sp_model::SLIDE_HEIGHT));
        let scale = (w / cx).min(h / cy);
        Geometry { scale, dx: (w - cx * scale) / 2.0, dy: (h - cy * scale) / 2.0 }
    }

    /// The deck's own slide, in the middle of ours.
    fn slide(&self) -> SlideRect {
        let (w, h) = (f64::from(sp_model::SLIDE_WIDTH), f64::from(sp_model::SLIDE_HEIGHT));
        let [x, y, w, h] = [self.dx, self.dy, w - 2.0 * self.dx, h - 2.0 * self.dy].map(|side| side as f32);
        SlideRect { x, y, w, h }
    }

    fn rect(&self, [x, y, w, h]: [f64; 4]) -> SlideRect {
        SlideRect {
            x: (x * self.scale + self.dx) as f32,
            y: (y * self.scale + self.dy) as f32,
            w: (w * self.scale) as f32,
            h: (h * self.scale) as f32,
        }
    }

    fn units(&self, emu: f64) -> f32 {
        (emu * self.scale) as f32
    }

    fn points(&self, points: f64) -> f32 {
        self.units(points * EMU_PER_POINT)
    }

    fn shadow(&self, cast: Cast) -> Shadow {
        Shadow {
            color: Rgba { a: 255, ..cast.colour },
            opacity: f32::from(cast.colour.a) / 255.0,
            angle: (360.0 - cast.turn).rem_euclid(360.0) as f32,
            offset: self.units(cast.away).min(MOST_SHADOW),
            blur: self.units(cast.blur).min(MOST_SHADOW),
        }
    }
}

/// A map from a group's child coordinates to the slide's, in EMU: `x' = x * sx + tx`.
#[derive(Clone, Copy)]
struct Place {
    sx: f64,
    sy: f64,
    tx: f64,
    ty: f64,
}

const IDENTITY: Place = Place { sx: 1.0, sy: 1.0, tx: 0.0, ty: 0.0 };

impl Place {
    fn apply(&self, [x, y, w, h]: [f64; 4]) -> [f64; 4] {
        [x * self.sx + self.tx, y * self.sy + self.ty, w * self.sx, h * self.sy]
    }

    /// The same for a shape turned this far (degrees). A group stretched more one way than the other
    /// stretches a shape that lies on its side the other way round.
    fn apply_turned(&self, boxed: [f64; 4], turn: f32) -> [f64; 4] {
        let [x, y, w, h] = self.apply(boxed);
        if !(45.0..135.0).contains(&turn.rem_euclid(180.0)) || self.sx == self.sy {
            return [x, y, w, h];
        }
        let (across, down) = (boxed[2] * self.sy, boxed[3] * self.sx);
        [x + (w - across) / 2.0, y + (h - down) / 2.0, across, down]
    }
}

/// Whether a shape's own form is a line or a connector.
fn is_line(shape: Node) -> bool {
    let form = child(shape, "spPr").and_then(|p| child(p, "prstGeom")).and_then(|form| form.attribute("prst"));
    form.is_some_and(|name| {
        matches!(name, "line" | "straightConnector1")
            || name.starts_with("bentConnector")
            || name.starts_with("curvedConnector")
    })
}

fn has_words(shape: Node) -> bool {
    let words = child(shape, "txBody").into_iter().flat_map(|body| body.descendants());
    words.filter(|n| is(*n, "t")).any(|n| n.text().is_some_and(|text| !text.trim().is_empty()))
}

/// An `xfrm`'s turn, in degrees.
fn turn_of(xfrm: Node) -> f32 {
    (num(xfrm, "rot").unwrap_or(0.0) / 60_000.0) as f32
}

/// How a shape or a picture is turned as it is seen: by its own turn, then by its camera's.
fn turn_seen(shape: Node) -> f32 {
    let camera = child(shape, "spPr").map_or(0.0, depth::turned_by_camera);
    (xfrm_of(shape).map_or(0.0, turn_of) + camera) % 360.0
}

/// An `xfrm`'s offset and extent, in EMU.
fn box_of(xfrm: Node) -> Option<[f64; 4]> {
    let off = child(xfrm, "off")?;
    let ext = child(xfrm, "ext")?;
    Some([num(off, "x")?, num(off, "y")?, num(ext, "cx")?, num(ext, "cy")?])
}

fn xfrm_of<'a, 'b>(shape: Node<'a, 'b>) -> Option<Node<'a, 'b>> {
    let properties = child(shape, "spPr").or_else(|| child(shape, "grpSpPr"))?;
    child(properties, "xfrm")
}

/// Whether neither a shape nor a group it is in, in its own part of the file, is turned or mirrored.
fn stands_upright(shape: Node) -> bool {
    let turned = |xfrm| turn_of(xfrm) != 0.0 || ["flipH", "flipV"].iter().any(|way| flag(xfrm, way) == Some(true));
    let own = |node: &Node| is(*node, "sp") || is(*node, "grpSp");
    !shape.ancestors().filter(own).any(|own| turn_seen(own) != 0.0 || xfrm_of(own).is_some_and(turned))
}

fn name_of(shape: Node) -> String {
    shape
        .children()
        .filter(Node::is_element)
        .find_map(|c| child(c, "cNvPr"))
        .and_then(|n| n.attribute("name"))
        .unwrap_or("")
        .chars()
        .take(LONGEST_NAME)
        .collect()
}

fn hidden(shape: Node) -> bool {
    shape.children().filter(Node::is_element).find_map(|c| child(c, "cNvPr")).and_then(|n| flag(n, "hidden"))
        == Some(true)
}

struct PlaceholderKey {
    kind: String,
    idx: Option<String>,
}

#[cfg(test)]
thread_local! {
    /// How many shapes were asked which placeholder they are, for the tests that count work.
    static ASKED: Cell<usize> = const { Cell::new(0) };
}

fn placeholder_of(shape: Node) -> Option<PlaceholderKey> {
    #[cfg(test)]
    ASKED.with(|asked| asked.set(asked.get() + 1));
    let properties = shape.children().filter(Node::is_element).find_map(|c| child(c, "nvPr"))?;
    let ph = child(properties, "ph")?;
    Some(PlaceholderKey {
        kind: ph.attribute("type").unwrap_or("obj").to_owned(),
        idx: ph.attribute("idx").map(str::to_owned),
    })
}

fn is_title(kind: &str) -> bool {
    matches!(kind, "title" | "ctrTitle")
}

/// The placeholders of a layout's or a master's shape tree, each found by what a slide's
/// placeholder asks for. Of several alike, the first in the tree. (A title and a centred title
/// are one kind.)
#[derive(Default)]
struct Placeholders {
    by_idx: HashMap<String, NodeId>,
    by_kind_and_idx: HashMap<(String, Option<String>), NodeId>,
    by_kind: HashMap<String, NodeId>,
}

fn one_title(kind: &str) -> &str {
    if is_title(kind) { "title" } else { kind }
}

impl Placeholders {
    fn add(&mut self, shape: NodeId, key: PlaceholderKey) {
        let kind = one_title(&key.kind).to_owned();
        if let Some(idx) = &key.idx {
            self.by_idx.entry(idx.clone()).or_insert(shape);
        }
        self.by_kind_and_idx.entry((kind.clone(), key.idx)).or_insert(shape);
        self.by_kind.entry(kind).or_insert(shape);
    }

    /// The layout's shape a slide's placeholder stands in for.
    fn in_layout(&self, key: &PlaceholderKey) -> Option<NodeId> {
        let kind = one_title(&key.kind);
        key.idx
            .as_ref()
            .filter(|idx| *idx != "0")
            .and_then(|idx| self.by_idx.get(idx))
            .or_else(|| self.by_kind_and_idx.get(&(kind.to_owned(), key.idx.clone())))
            .or_else(|| self.by_kind.get(kind))
            .copied()
    }

    /// The master's: it has a title, a body and the footers.
    fn in_master(&self, key: &PlaceholderKey) -> Option<NodeId> {
        let kind = match one_title(&key.kind) {
            kind @ ("title" | "dt" | "ftr" | "sldNum") => kind,
            _ => "body",
        };
        self.by_kind.get(kind).copied()
    }
}

/// A layout or a master, with what its slides take from it looked up once.
#[derive(Default)]
struct Base<'p> {
    /// None when it can't be read.
    document: Option<Doc<'p>>,
    rels: Rels,
    /// Its shapes that are no placeholders, which every slide of it shows.
    shapes: Vec<NodeId>,
    placeholders: Placeholders,
    background: Option<NodeId>,
    /// A master's text styles.
    styles: Option<NodeId>,
    map: Option<HashMap<String, String>>,
    /// Whether the master's shapes show on it.
    shows_master: bool,
}

impl<'p> Base<'p> {
    fn of(document: Doc<'p>, rels: Rels, is_master: bool) -> Base<'p> {
        let (mut shapes, mut placeholders) = (Vec::new(), Placeholders::default());
        for shape in tree_of(&document).into_iter().flat_map(|tree| tree.children()).filter(Node::is_element) {
            match placeholder_of(shape) {
                Some(key) => placeholders.add(shape.id(), key),
                None => shapes.push(shape.id()),
            }
        }
        let first = |name: &str| document.descendants().find(|n| is(*n, name)).map(|n| n.id());
        let (background, styles) = (first("bg"), first("txStyles"));
        let map = colour_map(&document, !is_master);
        let shows_master = shows_master(&document);
        Base { document: Some(document), rels, shapes, placeholders, background, styles, map, shows_master }
    }

    fn node(&self, id: Option<NodeId>) -> Option<Node<'_, 'p>> {
        self.document.as_ref()?.get_node(id?)
    }
}

/// Whether the shapes of what is under a slide or a layout show on it.
fn shows_master(document: &Document) -> bool {
    flag(document.root_element(), "showMasterSp").unwrap_or(true)
}

fn tree_of<'a, 'b>(document: &'a Document<'b>) -> Option<Node<'a, 'b>> {
    document.descendants().find(|n| is(*n, "spTree"))
}

/// What a slide's shapes inherit from, and where its pictures are.
struct Parts<'x, 'p> {
    rels: &'x Rels,
    /// The presentation's default text style, and (for a placeholder) the master's style for
    /// its kind of text.
    default_style: Option<Node<'x, 'p>>,
    master_styles: Option<Node<'x, 'p>>,
    layout: Option<&'x Base<'p>>,
    master: Option<&'x Base<'p>>,
}

/// How a colour shows with white behind it.
fn on_white(colour: Rgba) -> Rgba {
    let mixed =
        |own: u8| ((u32::from(own) * u32::from(colour.a) + 255 * (255 - u32::from(colour.a)) + 127) / 255) as u8;
    Rgba::rgb(mixed(colour.r), mixed(colour.g), mixed(colour.b))
}

fn base_object(name: &str, frame: SlideRect) -> Object {
    Object { name: name.to_owned(), frame: Some(frame), fill: None, ..Object::shape(Shape::Rectangle) }
}

/// How round a rounded rectangle's corners are, as a share of its shorter side.
fn corner_of(geometry: Option<Node>) -> f32 {
    let set = geometry
        .and_then(|g| child(g, "avLst"))
        .and_then(|list| children(list, "gd").next())
        .and_then(|guide| guide.attribute("fmla")?.trim().strip_prefix("val ")?.trim().parse::<f64>().ok())
        .filter(|share| share.is_finite());
    (set.unwrap_or(16_667.0) / 100_000.0).clamp(0.0, f64::from(Shape::CORNER_MOST)) as f32
}

/// The form of a shape, or of the placeholder it stands in for when it has none itself.
fn form_of<'a, 'i>(chain: &[Node<'a, 'i>]) -> Option<Node<'a, 'i>> {
    chain
        .iter()
        .find_map(|n| child(*n, "spPr")?.children().find(|c| matches!(c.tag_name().name(), "prstGeom" | "custGeom")))
}

/// How far in from each side of its frame (left, top, right, bottom) a shape's form has its words, in
/// slide units. In a diagram's drawing the words have a box of their own.
fn words_in_form(chain: &[Node], frame: SlideRect) -> [f32; 4] {
    let own = child(chain[0], "txXfrm").is_none();
    let boxed = chain.iter().find_map(|n| xfrm_of(*n).and_then(box_of));
    let form = form_of(chain).filter(|_| own).zip(boxed);
    let Some((sides, w, h)) = form.and_then(|(form, [_, _, w, h])| Some((forms::words(form, (w, h))?, w, h))) else {
        return [0.0; 4];
    };
    let (across, down) = (frame.w / w as f32, frame.h / h as f32);
    let [left, top, right, bottom] = sides.map(|side| side as f32);
    let (left, top, right, bottom) = (left * across, top * down, right * across, bottom * down);
    // One mirrored has its left at the right. (Words turn with one mirrored up and down, and then its
    // top is still above them, and its left at their right.)
    let mirrored = |name| xfrm_of(chain[0]).and_then(|xfrm| flag(xfrm, name)) == Some(true);
    if mirrored("flipH") != mirrored("flipV") { [right, top, left, bottom] } else { [left, top, right, bottom] }
}

/// What a form is drawn as: itself, where it has an outline of its own or by its name, or one of
/// the editor's shapes. Neither is a form we don't draw.
fn drawn_as<'a, 'i>(form: Option<Node<'a, 'i>>) -> (Option<Node<'a, 'i>>, Option<Shape>) {
    let preset = form.and_then(|form| form.attribute("prst")).unwrap_or("rect");
    let shape = match preset {
        "rect" | "flowChartProcess" => Some(Shape::Rectangle),
        "roundRect" => Some(Shape::RoundedRect),
        "ellipse" | "flowChartConnector" => Some(Shape::Ellipse),
        // (One with its tip to a side is an outline.)
        "triangle" if form.is_some_and(|form| crate::pptx_outline::is_adjusted(form, "adj", 50_000.0)) => None,
        "triangle" | "flowChartExtract" => Some(Shape::Triangle),
        "rtTriangle" => Some(Shape::RightTriangle),
        "diamond" | "flowChartDecision" => Some(Shape::Rhombus),
        _ => None,
    };
    let custom = form.filter(|form| match is(*form, "custGeom") {
        true => !is_whole_box(*form),
        false => shape.is_none() && forms::has(preset),
    });
    (custom, shape.filter(|_| custom.is_none()))
}

/// The shape a picture is cut to, where the slide has it: a circle, or rounded corners.
fn cut_to(preset: &str, corner: Option<f32>, frame: SlideRect) -> Option<ImageMask> {
    let square = (frame.w - frame.h).abs() <= frame.w.max(frame.h) * 0.02;
    match preset {
        "ellipse" | "flowChartConnector" if square => Some(ImageMask::Circle),
        "roundRect" if corner.is_some() => Some(ImageMask::Rounded),
        _ => None,
    }
}

/// A picture kept: its name, and the bytes of its file.
type Kept = (String, u64);
/// What was kept of one picture, by the part of it shown (`None` when it can't be kept).
/// What sets a repeated picture apart: its part, the piece of it, the box and how it is repeated.
type RepeatedKey = (String, [u32; 4], [u32; 2], [[u64; 2]; 3], [bool; 2], picture_colours::Changes);
type Crops = HashMap<(Option<[u32; 4]>, picture_colours::Changes), Option<Kept>>;

type Save<'a> = dyn FnMut(&[u8], &str, Option<[f32; 4]>) -> Result<Kept, String> + 'a;

/// One slide being read.
struct SlideCx<'a, 'p> {
    reader: &'a Reader<'p>,
    geometry: Geometry,
    save: &'a mut Save<'a>,
    theme: &'a Theme,
    map: HashMap<String, String>,
    objects: Vec<Object>,
    flags: Vec<String>,
    /// While a diagram's drawing is read: a diagram inside one isn't followed.
    in_diagram: bool,
    /// Whether the diagram being read is in a group that is turned or mirrored.
    diagram_turned: bool,
    /// Meanwhile, the colour of the words in its shapes, by the shape's id.
    diagram_words: HashMap<String, Rgba>,
    /// The same for a chart, and what a chart's words start from.
    in_chart: bool,
    words_from: Option<Level>,
    /// The plots of the slide's charts that the file has no place for, and how many objects were
    /// there before anything could lie on each. Each as an object, to be turned with its group.
    own_plots: Vec<(usize, Object)>,
    /// What the group being read is filled with, for the shapes that take it.
    group_fill: Option<(Fill, SlideRect)>,
    /// What fills the slide's background, for the shapes filled with the same (`useBgFill`).
    behind: Option<Fill>,
    /// The file of that background's picture, where it is one that covers all of the slide.
    behind_from: Option<String>,
    /// The objects, by their place among `objects`, whose gradient is still the whole background's:
    /// each gets its part of it where it comes to stand.
    as_behind: HashSet<usize>,
    /// How wide the boxes of words that don't break have to be, by their place among `objects`.
    unbroken: HashMap<usize, f32>,
    /// The steps of its outlines so far (see [`Amounts::steps`]).
    steps: Cell<usize>,
    /// The letters the pictures before its lines are saved as so far.
    sign_letters: Cell<usize>,
    /// How much further than their shape the words of some objects are turned, by the object's
    /// place among `objects`: a mirrored group turns the shapes in it the other way, not these.
    leaning: HashMap<usize, f32>,
    /// Which of the objects have a shadow that falls the same way however they are turned.
    still: HashSet<usize>,
    /// Which of the objects are pictures that something may show through, with the picture's part where
    /// only its dots can tell.
    see_through: HashMap<usize, Option<String>>,
    /// While a table's cell or a diagram's shape is read: what the table's style, or the diagram's
    /// colours, say of its words.
    cell_look: Option<Level>,
    /// The styles of the slide's tables.
    table_looks: tables::Looks,
    /// The letters of what was read, less those seen in a picture drawn in its stead.
    letters: Letters,
    /// Whether the clicks of the slide, or of its layout or master, are its videos' alone, by where that
    /// part lies in memory: all three are kept as long as this is.
    video_clicks: HashMap<*const (), bool>,
    /// What the slide's animation does.
    clicks: Option<clicks::Clicks<'a>>,
    /// Which objects each of the slide's own shapes became, by the shape's id in the file.
    made: Vec<(&'a str, std::ops::Range<usize>)>,
    /// Where each paragraph of the file is in a text object, by the object's place.
    paragraphs: HashMap<usize, Vec<Option<[u16; 2]>>>,
}

/// How far words written down or up the side of their box are turned.
fn written_on_side(vert: Option<&str>) -> f32 {
    match vert {
        Some("vert" | "eaVert" | "mongolianVert") => 90.0,
        Some("vert270") => 270.0,
        _ => 0.0,
    }
}

/// The box that covers this one once it is turned by a quarter.
fn on_its_side(rect: SlideRect) -> SlideRect {
    let (mx, my) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    SlideRect { x: mx - rect.h / 2.0, y: my - rect.w / 2.0, w: rect.h, h: rect.w }
}

/// A box's margins (left, top, right, bottom) as they are for words turned in it.
fn margins_on_side([left, top, right, bottom]: [f32; 4], side: f32) -> [f32; 4] {
    match side {
        90.0 => [top, right, bottom, left],
        270.0 => [bottom, left, top, right],
        _ => [left, top, right, bottom],
    }
}

/// How a shape's text takes its look from the master.
#[derive(Clone, Copy, PartialEq)]
enum Style {
    Title,
    Body,
    Other,
}

fn style_of(key: &PlaceholderKey) -> Style {
    if is_title(&key.kind) {
        Style::Title
    } else if matches!(key.kind.as_str(), "dt" | "ftr" | "sldNum") {
        Style::Other
    } else {
        Style::Body
    }
}

/// A shape's line and fill, from its own properties or from the theme style it names.
struct Look {
    fill: Option<Fill>,
    /// The fill is the one of the group the shape is in.
    of_group: bool,
    stroke: Option<StrokeLook>,
    shadow: Option<Shadow>,
    /// Its shadow falls the same way however it is turned.
    still: bool,
}

impl Look {
    /// The shadow of what it is filled with, as strong as that is solid. What has no fill casts
    /// none here: ours is that of the whole box.
    fn shadow_of_fill(&self) -> Option<Shadow> {
        let solid = match self.fill.as_ref()? {
            Fill::Solid(colour) => colour.a,
            Fill::Gradient(from, to) => to.colours(*from).map(|(_, colour)| colour.a).min().unwrap_or(from.a),
            _ => return None,
        };
        self.shadow_of(solid)
    }

    /// The shadow of its line, for what is only that.
    fn shadow_of_line(&self) -> Option<Shadow> {
        self.shadow_of(self.stroke?.color.a)
    }

    fn shadow_of(&self, solid: u8) -> Option<Shadow> {
        let cast = self.shadow.filter(|_| solid > 0)?;
        Some(Shadow { opacity: cast.opacity * f32::from(solid) / 255.0, ..cast })
    }
}

/// Whether a picture's file can have no clear dots: a JPEG, or a PNG that has no room for them.
fn has_no_clear_dots(bytes: &[u8]) -> bool {
    if bytes.starts_with(b"\xff\xd8") {
        return true;
    }
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || !matches!(bytes.get(25), Some(0 | 2 | 3)) {
        return false;
    }
    // A plain one may still name clear colours, before its data begins.
    let mut at = 8;
    for _ in 0..100 {
        let Some(head) = bytes.get(at..at + 8) else { return false };
        match &head[4..] {
            b"tRNS" => return false,
            b"IDAT" => return true,
            _ => at += 12 + u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize,
        }
    }
    false
}

/// What [`frame_kind`] says (or "something"), as a slide's reason to be checked says it, in the
/// language set.
fn kind_shown(kind: &str) -> String {
    match kind {
        "a table" => t("notices.pptx.kind.table", "a table").to_owned(),
        "a chart" => t("notices.pptx.kind.chart", "a chart").to_owned(),
        "a diagram" => t("notices.pptx.kind.diagram", "a diagram").to_owned(),
        "an equation" => t("notices.pptx.kind.equation", "an equation").to_owned(),
        "an embedded object" => t("notices.pptx.kind.embedded", "an embedded object").to_owned(),
        "something" => t("notices.pptx.kind.something", "something").to_owned(),
        other => other.to_owned(),
    }
}

/// The picture a file keeps of an object, in a `p:pic` somewhere under this.
fn picture_in(of: Node, parts: &Parts) -> Option<String> {
    let pictures = of.descendants().filter(|n| is(*n, "pic"));
    let mut blips = pictures.flat_map(|picture| picture.descendants().filter(|n| is(*n, "blip")));
    blips.find_map(|blip| svg::picture_id(blip).and_then(|id| parts.rels.get(id)).map(|(_, path)| path.clone()))
}

/// A reason to check a slide: an object came in as its picture.
fn came_in_as_picture(kind: &str) -> String {
    tf("notices.pptx.as_picture", "{what} came in as its picture", &[("what", &kind_shown(kind))])
}

/// A reason to check a slide: an object couldn't come in.
fn could_not_come_in(kind: &str) -> String {
    tf("notices.pptx.not_in", "{what} couldn't come in", &[("what", &kind_shown(kind))])
}

/// What a frame or the newer form of an object holds, in a few words: a table, a chart, a
/// diagram or an embedded object.
fn frame_kind(frame: Node) -> &'static str {
    if frame.descendants().any(|n| is(n, "tbl")) {
        "a table"
    } else if frame.descendants().any(|n| is(n, "oMath")) {
        "an equation"
    } else if frame.descendants().any(|n| is(n, "chart")) {
        "a chart"
    } else if frame.descendants().any(|n| is(n, "relIds")) {
        "a diagram"
    } else {
        "an embedded object"
    }
}

/// How many there are of each letter; spaces aren't counted.
type Letters = HashMap<char, i64>;

fn count_letters(words: &str, times: i64, letters: &mut Letters) {
    for letter in words.chars().filter(|c| !c.is_whitespace()) {
        *letters.entry(letter).or_default() += times;
    }
}

/// Counts the letters of all the words in a part of a slide, whatever they are the words of:
/// apart from what is left out on purpose, which is hidden shapes, the slide's number and the
/// date, and the older of two forms of a thing.
fn count_words(at: Node, times: i64, letters: &mut Letters) {
    match at.tag_name().name() {
        "t" => return count_letters(at.text().unwrap_or(""), times, letters),
        "sp" | "pic" | "cxnSp" | "grpSp" | "graphicFrame" if hidden(at) => return,
        "sp" if number_or_date(at) => return,
        "fld" if field_left_out(at) => return,
        "AlternateContent" => {
            if let Some(form) = child(at, "Choice").or_else(|| child(at, "Fallback")) {
                count_words(form, times, letters);
            }
            return;
        }
        _ => {}
    }
    for inside in at.children().filter(Node::is_element) {
        count_words(inside, times, letters);
    }
}

/// Whether a shape is the placeholder of the slide's number or the date, and shows it: words
/// somebody typed there instead are the slide's own.
fn number_or_date(shape: Node) -> bool {
    let ph = shape.children().filter(Node::is_element).find_map(|c| child(c, "nvPr")).and_then(|p| child(p, "ph"));
    let words = |shape: Node| {
        let runs = |name: &'static str| {
            let body = child(shape, "txBody").into_iter().flat_map(|body| children(body, "p"));
            body.flat_map(move |paragraph| children(paragraph, name))
        };
        // ("Page" beside the slide's number says nothing without it.)
        let counted = |field: Node| field.attribute("type").is_some_and(|kind| kind.starts_with("slidenum"));
        !runs("fld").any(counted)
            && runs("r").any(|run| child(run, "t").and_then(|t| t.text()).is_some_and(|words| !words.trim().is_empty()))
    };
    ph.and_then(|ph| ph.attribute("type")).is_some_and(|kind| matches!(kind, "sldNum" | "dt")) && !words(shape)
}

/// Whether an outline of its own (`custGeom`) is just the box it stands in, corner to corner:
/// some programs write every picture so.
fn is_whole_box(outline: Node) -> bool {
    let mut paths = child(outline, "pathLst").into_iter().flat_map(|list| children(list, "path"));
    let (Some(path), None) = (paths.next(), paths.next()) else { return false };
    let (Some(wide), Some(high)) = (num(path, "w"), num(path, "h")) else { return false };
    let mut corners: Vec<(bool, bool)> = Vec::new();
    for step in path.children().filter(Node::is_element) {
        match step.tag_name().name() {
            "moveTo" if corners.is_empty() => {}
            "lnTo" if (1..6).contains(&corners.len()) => {}
            "close" => continue,
            _ => return false,
        }
        let side = |name: &str, whole: f64| {
            let at = num(child(step, "pt")?, name)?;
            let near = whole.abs() * 0.001;
            if at.abs() <= near { Some(false) } else { ((at - whole).abs() <= near).then_some(true) }
        };
        let (Some(x), Some(y)) = (side("x", wide), side("y", high)) else { return false };
        if corners.last() != Some(&(x, y)) {
            corners.push((x, y));
        }
    }
    if corners.len() == 5 && corners.first() == corners.last() {
        corners.pop();
    }
    let all = HashSet::<&(bool, bool)>::from_iter(&corners).len() == 4;
    // From each corner to the one beside it, not across.
    wide > 0.0
        && high > 0.0
        && corners.len() == 4
        && all
        && corners.windows(2).all(|w| (w[0].0 == w[1].0) != (w[0].1 == w[1].1))
}

/// Whether a field is the slide's number or the date.
fn field_left_out(field: Node) -> bool {
    field.attribute("type").is_some_and(|t| t.starts_with("slidenum") || t.starts_with("datetime"))
}

/// What a paragraph is made of: runs, breaks, fields and equations, the newer form of what has two.
fn paragraph_parts<'a, 'b>(paragraph: Node<'a, 'b>) -> Vec<Node<'a, 'b>> {
    let mut parts = Vec::new();
    for at in paragraph.children().filter(Node::is_element) {
        match is(at, "AlternateContent").then(|| child(at, "Choice").or_else(|| child(at, "Fallback"))) {
            Some(form) => parts.extend(form.into_iter().flat_map(|form| form.children()).filter(Node::is_element)),
            None => parts.push(at),
        }
    }
    parts
}

/// Turns or mirrors an object around a point with the group it is in: by degrees, across, and
/// upside down.
fn move_with_group(object: &mut Object, (mx, my): (f32, f32), turn: f32, (flip_h, flip_v): (bool, bool), leaning: f32) {
    let Some(frame) = &mut object.frame else { return };
    let (mut dx, mut dy) = (frame.x + frame.w / 2.0 - mx, frame.y + frame.h / 2.0 - my);
    if flip_h {
        dx = -dx;
    }
    if flip_v {
        dy = -dy;
    }
    let (sin, cos) = turn.to_radians().sin_cos();
    frame.x = mx + dx * cos - dy * sin - frame.w / 2.0;
    frame.y = my + dx * sin + dy * cos - frame.h / 2.0;
    if flip_h != flip_v {
        object.rotation = 2.0 * leaning - object.rotation;
    }
    if matches!(object.kind, ObjectKind::Text { .. }) {
        // Words are never mirrored: upside down, they are turned.
        object.rotation += if flip_v { 180.0 } else { 0.0 };
    } else {
        object.flip_h ^= flip_h;
        object.flip_v ^= flip_v;
    }
    object.rotation = (object.rotation + turn) % 360.0;
}

/// The words of a paragraph, with a new line for each break in it.
fn paragraph_words(paragraph: Node) -> String {
    let mut words = String::new();
    for part in paragraph_parts(paragraph) {
        match part.tag_name().name() {
            "br" => words.push('\n'),
            "r" | "fld" => children(part, "t").filter_map(|t| t.text()).for_each(|t| words += t),
            _ => {}
        }
    }
    words
}

impl<'a, 'p> SlideCx<'a, 'p> {
    fn colours(&self) -> Colours<'_> {
        Colours { theme: self.theme, map: &self.map, placeholder: None }
    }

    fn flag(&mut self, why: &str) {
        if !self.flags.iter().any(|f| f == why) {
            self.flags.push(why.to_owned());
        }
    }

    /// Puts an object with this look's shadow on the slide.
    fn put_shadowed(&mut self, object: Object, still: bool) {
        if still {
            self.still.insert(self.objects.len());
        }
        self.put(object);
    }

    /// Turns the shadows that fall one way whatever the shape does back to that way. Ours turn
    /// and are mirrored with their object, which by now stands as it will.
    fn keep_shadows_still(&mut self) {
        for (at, object) in self.objects.iter_mut().enumerate() {
            if !self.still.contains(&at) {
                continue;
            }
            let (turn, over, down) = (object.rotation, object.flip_h, object.flip_v);
            let set = |cast: &mut Shadow| {
                let angle = cast.angle + turn;
                let angle = if over { 180.0 - angle } else { angle };
                cast.angle = if down { -angle } else { angle }.rem_euclid(360.0);
            };
            object.shadow.as_mut().map(set);
            if let ObjectKind::Text { style, .. } = &mut object.kind {
                style.shadow_look.as_mut().map(set);
            }
        }
    }

    /// Gives what is filled with the background the part of its gradient behind it, now that
    /// everything stands as it will.
    fn take_parts_of_background(&mut self) {
        let Some(Fill::Gradient(from, gradient)) = &self.behind else { return };
        for at in self.as_behind.drain() {
            let Some(object) = self.objects.get_mut(at) else { continue };
            let Some(frame) = object.frame else { continue };
            (object.fill, object.gradient) = match fills::part_of(*from, gradient, sp_model::WHOLE_SLIDE, object, frame)
            {
                Fill::Gradient(from, gradient) => (Some(from), Some(gradient)),
                Fill::Solid(colour) => (Some(colour), None),
                _ => continue,
            };
        }
    }

    /// Cuts what hangs over the edge of a slide that isn't as wide or as high as ours, from this object on:
    /// it would show in the room beside the slide. One that flies there, as it comes or leaves, too.
    /// Words never lose letters to it, as they may run wider in our typeface than in theirs; and what fills
    /// all of our screen does so as a background does, but for a picture that something may show through.
    fn cut_at_the_edge(&mut self, from: usize) {
        let edge = self.geometry.slide();
        if edge.x < 0.5 && edge.y < 0.5 {
            return;
        }
        for (at, object) in self.objects.iter_mut().enumerate().skip(from) {
            let Some(placed) = object.frame else { continue };
            let words = matches!(&object.kind, ObjectKind::Text { text, .. } if !text.trim().is_empty());
            let fills = object.rotation == 0.0
                && placed.x < 0.5
                && placed.y < 0.5
                && placed.x + placed.w > sp_model::SLIDE_WIDTH - 0.5
                && placed.y + placed.h > sp_model::SLIDE_HEIGHT - 0.5
                && !self
                    .see_through
                    .get(&at)
                    .is_some_and(|path| path.as_ref().is_none_or(|path| self.reader.shows_clear_dots(path)));
            if words || fills {
                continue;
            }
            let leaves =
                |moment: &sp_model::Moment| moment.effect == sp_model::BuildEffect::Fly || moment.moves_to().is_some();
            let flies = object.moments.iter().any(leaves);
            if flies || reaches_over(object, placed, edge) {
                object.cut = Some(sp_model::Cut { edge, placed });
            }
        }
    }

    /// Takes the objects from this place on off the slide, with what is noted of them by their place.
    fn keep_objects(&mut self, count: usize) {
        self.objects.truncate(count);
        self.still.retain(|at| *at < count);
        self.see_through.retain(|at, _| *at < count);
        self.as_behind.retain(|at| *at < count);
        self.leaning.retain(|at, _| *at < count);
        self.unbroken.retain(|at, _| *at < count);
        self.paragraphs.retain(|at, _| *at < count);
    }

    /// Puts an object on the slide.
    fn put(&mut self, object: Object) {
        // (A place that is no number would be saved as nothing, and the whole file refused for it
        // at the next start. One so far away would be none once its group turns it.)
        if object.frame.is_some_and(|f| ![f.x, f.y, f.w, f.h].iter().all(|side| side.abs() <= 1e9)) {
            self.leaning.remove(&self.objects.len());
            self.still.remove(&self.objects.len());
            self.see_through.remove(&self.objects.len());
            self.unbroken.remove(&self.objects.len());
            self.paragraphs.remove(&self.objects.len());
            self.flag(&could_not_come_in("something"));
            return;
        }
        if self.reader.counts.add(|now| &mut now.objects, 1) {
            self.objects.push(object);
        }
    }

    /// Keeps a picture from the package, once however many slides show it.
    fn picture(&mut self, path: &str, crop: Option<[f32; 4]>, changes: &picture_colours::Changes) -> Option<Kept> {
        let (media, ending) = self.reader.media(path)?;
        let bytes = &*media;
        let part = (crop.map(|crop| crop.map(f32::to_bits)), *changes);
        let changed = changes[0].is_some();
        if let Some(found) = self.reader.pictures.borrow().get(path).and_then(|kept| kept.get(&part)) {
            return found.clone();
        }
        let counts = self.reader.counts;
        if crop.is_some() || changed {
            // (One too large isn't unpacked.)
            let bounds = Bounds { pixels: crate::deck::MOST_PIXELS, ..Bounds::default() };
            let pixels = stored_size(std::io::Cursor::new(bytes), &bounds).map_or(0, |(w, h)| {
                w as usize * h as usize
                    + crop.map_or(0, |crop| crate::deck::with_room(w, h, crop).map_or(0, |all| all.dots()))
            });
            if !counts.add(|now| &mut now.cut, 1) || !counts.add(|now| &mut now.unpacked, pixels.div_ceil(1_000)) {
                return None;
            }
        }
        let saved = if bytes.is_empty() {
            None
        } else if changed {
            picture_colours::changed(bytes, way_of(crop), changes)
                .and_then(|(file, ending)| (self.save)(&file, ending, crop).ok())
        } else {
            (self.save)(bytes, &ending, crop).ok()
        };
        if let (true, Some((_, size))) = (crop.is_some() || changed, &saved) {
            counts.add(|now| &mut now.cut_size, *size as usize);
        }
        self.reader.pictures.borrow_mut().entry(path.to_owned()).or_default().insert(part, saved.clone());
        saved
    }

    fn picture_object(&mut self, name: &str, frame: SlideRect, path: &str, shown: Shown) -> Option<Object> {
        let over =
            shown.repeated.and_then(|how| self.whole_picture(path, shown.crop, Some(how), frame, &shown.colours, None));
        if shown.repeated.is_some_and(|how| how.over_slide) && over.is_none() {
            // (All of the background in one shape would be wrong.)
            return None;
        }
        if shown.repeated.is_some() && over.is_none() {
            self.flag(t("notices.pptx.picture_stretched", "a repeated picture came in stretched"));
        }
        let (file, _) = over.or_else(|| self.picture(path, shown.crop, &shown.colours)).or_else(|| {
            // (With its own colours where they can't be changed.)
            let plain = shown.colours[0].is_some().then(|| self.picture(path, shown.crop, &WHOLE.colours)).flatten()?;
            self.flag_colours();
            Some(plain)
        })?;
        let mut object = base_object(name, frame);
        object.kind = ObjectKind::image(file, None, ImageFit::Stretch);
        object.opacity = shown.opacity;
        Some(object)
    }

    /// A picture as large as the box `frame`, repeated over it (`how`) or stretched, with the colours
    /// laid over it.
    fn whole_picture(
        &mut self,
        path: &str,
        crop: Option<[f32; 4]>,
        how: Option<Repeated>,
        frame: SlideRect,
        changes: &picture_colours::Changes,
        over: Option<&overlays::Over>,
    ) -> Option<Kept> {
        let (media, _) = self.reader.media(path)?;
        let bytes = &*media;
        if !(1.0..=WIDEST_REPEATED).contains(&frame.w) || !(1.0..=WIDEST_REPEATED).contains(&frame.h) {
            return None;
        }
        let size = [frame.w.round() as u32, frame.h.round() as u32];
        // One a master's shape has is asked for again on every slide.
        let part = crop.map_or([u32::MAX; 4], |crop| crop.map(f32::to_bits));
        let stretched = how.is_none();
        let how = how.unwrap_or(Repeated {
            scale: [0.0; 2],
            from: [0.0; 2],
            corner: [0.0; 2],
            mirrored: [false; 2],
            over_slide: false,
        });
        // The slide's own box for a background, which on a slide of another shape is not all of
        // the screen: the pictures start at its corner.
        let own = match frame {
            _ if how.over_slide => sp_model::WHOLE_SLIDE,
            sp_model::WHOLE_SLIDE => self.geometry.slide(),
            frame => frame,
        };
        let corner = [own.x - frame.x + own.w * how.corner[0] as f32, own.y - frame.y + own.h * how.corner[1] as f32];
        let corner: [f64; 2] =
            std::array::from_fn(|side| f64::from(corner[side]) + how.from[side] * self.geometry.scale);
        let how_bits = [how.scale, corner, how.corner].map(|pair| pair.map(f64::to_bits));
        // (No part of a package has a line's end in its name.)
        let named = over.map_or_else(|| path.to_owned(), |over| format!("{path}\n{}", over.key()));
        let key = (named, part, size, how_bits, how.mirrored, *changes);
        if let Some(found) = self.reader.repeated.borrow().get(&key) {
            return found.clone();
        }
        let bounds = Bounds { pixels: crate::deck::MOST_PIXELS, ..Bounds::default() };
        let (wide, high) = stored_size(std::io::Cursor::new(bytes), &bounds).ok()?;
        let dots = (wide as usize * high as usize + size[0] as usize * size[1] as usize).div_ceil(1_000);
        let counts = self.reader.counts;
        if !counts.add(|now| &mut now.cut, 1) || !counts.add(|now| &mut now.unpacked, dots) {
            return None;
        }
        let mut made = || {
            let picture = crate::picture_reading::pixels(std::io::Cursor::new(bytes), 0, way_of(crop), &bounds).ok()?;
            let [left, top, right, bottom] = crop.unwrap_or([0.0; 4]);
            let part = |from: f32, to: f32, dots: u32| {
                let first = ((from * dots as f32).round() as u32).min(dots - 1);
                (first, (((1.0 - to) * dots as f32).round() as u32).clamp(first + 1, dots) - first)
            };
            let ((x, w), (y, h)) = match crop {
                // (To the dot what is shown behind it.)
                Some(crop) if how.over_slide => {
                    let [x, y, w, h] = crate::deck::part_of(wide, high, crop);
                    ((x, w), (y, h))
                }
                _ => (part(left, right, wide), part(top, bottom, high)),
            };
            let mut picture = if crop.is_some() { picture.crop_imm(x, y, w, h) } else { picture }.into_rgba8();
            picture_colours::change_all(&mut picture, changes);
            let (own, inch) = (picture.dimensions(), dots_an_inch(bytes));
            let long = |dots: u32, inch: f64, share: f64| {
                (f64::from(dots) / inch * 914_400.0 * share * self.geometry.scale).max(1.0)
            };
            let mut tile = [long(own.0, inch[0], how.scale[0]), long(own.1, inch[1], how.scale[1])];
            if stretched {
                tile = size.map(f64::from);
            }
            if how.over_slide {
                // (As large as it is drawn, not cut to whole dots of its own: a small one would be seen
                // to have moved.)
                tile = [sp_model::SLIDE_WIDTH, sp_model::SLIDE_HEIGHT].map(f64::from);
            }
            let start = std::array::from_fn(|side| corner[side] - tile[side] * how.corner[side]);
            let mut all = repeat(picture, size, tile, start, how.mirrored);
            if let Some(over) = over {
                over.lay(&mut all);
            }
            let mut png = std::io::Cursor::new(Vec::new());
            all.write_to(&mut png, image::ImageFormat::Png).ok()?;
            (self.save)(png.get_ref(), "png", None).ok()
        };
        let saved = made();
        if let Some((_, size)) = &saved {
            counts.add(|now| &mut now.cut_size, *size as usize);
        }
        self.reader.repeated.borrow_mut().insert(key, saved.clone());
        saved
    }

    /// Fills the whole slide with a background fill.
    fn background(&mut self, fill: Fill, rels: &Rels) {
        let whole = sp_model::WHOLE_SLIDE;
        // (Said once, for the slide and for the shapes on it that are filled as it is.)
        let fill = match fill {
            Fill::None => Fill::Solid(Rgba::WHITE),
            Fill::Solid(colour) => Fill::Solid(on_white(colour)),
            other => other,
        };
        self.behind = Some(fill.clone());
        match fill {
            Fill::None => {}
            Fill::Solid(colour) => {
                let mut object = base_object("Background", whole);
                object.fill = Some(colour);
                self.put(object);
            }
            Fill::Gradient(from, gradient) => {
                let mut colours = gradient.stops.iter().map(|stop| stop.color).chain([from, gradient.to]);
                let solid = colours.all(|colour| colour.a == 255);
                let mut object = base_object("Background", whole);
                object.fill = Some(from);
                object.gradient = Some(gradient);
                self.put_background(object, solid);
            }
            Fill::Picture(id, shown) => {
                let path = rels.get(&id).map(|(_, p)| p.clone());
                let solid = shown.opacity >= 1.0
                    && !leaves_room(shown.crop)
                    && !picture_colours::clears(&shown.colours)
                    && path.as_deref().and_then(|p| self.reader.media(p)).is_some_and(|(b, _)| has_no_clear_dots(&b));
                self.behind_from = path.clone().filter(|_| solid && shown.repeated.is_none());
                match path.and_then(|p| self.picture_object("Background", whole, &p, shown)) {
                    Some(object) => self.put_background(object, solid),
                    None => self.flag(t("notices.pptx.background_unread", "a background picture couldn't be read")),
                }
            }
        }
    }

    /// Puts a background on the slide. Where one isn't `solid` it is white: beside a picture that doesn't
    /// fill the slide, and through a faded or clear one or colours that let light through.
    fn put_background(&mut self, object: Object, solid: bool) {
        if !solid {
            let mut white = base_object("Background", sp_model::WHOLE_SLIDE);
            white.fill = Some(Rgba::WHITE);
            self.put(white);
        }
        self.put(object);
    }

    /// The part of the slide's background picture that is behind a shape in this box, and the picture's
    /// file. `None` where it isn't known, and for a shape that is turned or mirrored, by itself, with a
    /// group or with the diagram it is in: its picture would be too.
    fn picture_behind(&self, shape: Node, frame: SlideRect) -> Option<(Fill, String)> {
        let Some(Fill::Picture(id, shown)) = &self.behind else { return None };
        let from = self.behind_from.clone()?;
        if self.diagram_turned || !stands_upright(shape) {
            return None;
        }
        let fits = |side: f32| (1.0..=WIDEST_REPEATED).contains(&side);
        if !fits(frame.w) || !fits(frame.h) {
            return None;
        }
        let over = Repeated {
            // (Unlike any other's, by which the pictures made are told apart.)
            scale: [-1.0; 2],
            from: [0.0; 2],
            corner: [0.0; 2],
            mirrored: [false; 2],
            over_slide: true,
        };
        let shown = Shown { repeated: Some(over), ..*shown };
        Some((Fill::Picture(id.clone(), shown), from))
    }

    /// The slide's background: its own, else its layout's, else its master's, else white.
    fn add_background(&mut self, sources: &[(Option<Node>, &Rels)]) {
        for (bg, rels) in sources {
            let Some(bg) = *bg else { continue };
            let pattern = child(bg, "bgPr").and_then(|own| picture_colours::pattern(own, &self.colours()));
            if let Some(pattern) = pattern
                && let Some(object) = self.pattern_object("Background", sp_model::WHOLE_SLIDE, pattern)
            {
                self.behind = Some(Fill::Solid(on_white(pattern.1)));
                self.put_background(object, pattern.1.a == 255 && pattern.2.a == 255);
                return;
            }
            let fill = if let Some(properties) = child(bg, "bgPr") {
                let mut fill = read_fill(properties, &self.colours());
                let own = child(properties, "gradFill");
                fill.iter_mut().for_each(|fill| fills::turn_to_box(fill, own, sp_model::WHOLE_SLIDE));
                fill
            } else if let Some(reference) = child(bg, "bgRef") {
                self.background_style(reference)
            } else {
                None
            };
            if let Some(fill) = fill {
                if matches!(fill, Fill::Picture(..)) && child(bg, "bgPr").is_none() {
                    // A picture of the theme's: the id is one of the theme's links.
                    let of_theme = self.reader.rels(&self.theme.path);
                    self.background(fill, &of_theme);
                } else {
                    self.background(fill, rels);
                }
                return;
            }
        }
        self.background(Fill::Solid(Rgba::WHITE), &Rels::new());
    }

    /// A `bgRef`: one of the theme's background fill styles, in the colour the reference names.
    fn background_style(&self, reference: Node) -> Option<Fill> {
        let nth = (num(reference, "idx")? as usize).checked_sub(1001)?;
        self.theme_fill("bgFillStyleLst", nth, reference)
    }

    /// One of the fills in a list of the theme's, in the colour a reference to it names.
    fn theme_fill(&self, list: &str, nth: usize, reference: Node) -> Option<Fill> {
        let placeholder = self.colours().inside(reference);
        let colours = Colours { theme: self.theme, map: &self.map, placeholder };
        let theme = self.reader.theme(&self.theme.path)?;
        self.reader.counts.add(|now| &mut now.again, theme.descendants().len());
        let list = theme.descendants().find(|n| is(*n, list))?;
        let style = list.children().filter(Node::is_element).nth(nth)?;
        let mut fill = read_fill_element(style, &colours).or_else(|| placeholder.map(Fill::Solid))?;
        if is(list, "bgFillStyleLst") {
            fills::turn_to_box(&mut fill, Some(style), sp_model::WHOLE_SLIDE);
        }
        Some(fill)
    }

    /// The theme's own style number `idx` (from 1) of a kind: `fillStyleLst`, `lnStyleLst`…
    fn theme_style<T>(&self, list: &str, idx: f64, read: impl Fn(Node) -> Option<T>) -> Option<T> {
        // (Few of each: only so many are looked through, as every shape may ask.)
        let within =
            |node: Node<'_, '_>, name: &str| node.children().take(MOST_LEVELS).find(|n| is(*n, name)).map(|n| n.id());
        let theme = self.reader.theme(&self.theme.path)?;
        let elements = theme.get_node(within(theme.root_element(), "themeElements")?)?;
        let formats = theme.get_node(within(elements, "fmtScheme")?)?;
        let list = theme.get_node(within(formats, list)?)?;
        let at = (idx as usize).checked_sub(1).filter(|at| *at < MOST_LEVELS)?;
        let style = list.children().take(MOST_LEVELS).filter(Node::is_element).nth(at)?;
        self.reader.counts.add(|now| &mut now.again, style.descendants().len()).then(|| read(style))?
    }

    /// The theme's line number `idx` in a colour: how wide it says it is, and the colour it makes of
    /// that one. `None` where it shows none.
    fn theme_line(&self, idx: f64, colour: Rgba) -> Option<(Option<f64>, Rgba)> {
        let own = Colours { placeholder: Some(colour), ..self.colours() };
        let style = self.theme_style("lnStyleLst", idx, |style| Some((num(style, "w"), read_fill(style, &own))));
        match style {
            Some((_, Some(Fill::None))) => None,
            Some((wide, Some(Fill::Solid(made) | Fill::Gradient(made, _)))) => Some((wide, made)),
            other => Some((other.and_then(|(wide, _)| wide), colour)),
        }
    }

    /// A shape's fill, line and shadow: what it says itself, then its own style's, then those of the
    /// layout's and master's shapes it follows (the rest of `chain`).
    fn look(&self, chain: &[Node], uses_style: bool) -> Look {
        let colours = self.colours();
        let (own, followed) = chain.split_at(chain.len().min(1));
        let mut of_group = false;
        let mut said = |shapes: &[Node]| {
            shapes.iter().filter_map(|n| child(*n, "spPr")).find_map(|p| {
                // `grpFill`: what the group it is in is filled with.
                of_group = child(p, "grpFill").is_some();
                if of_group { self.group_fill.as_ref().map(|(fill, _)| fill.clone()) } else { read_fill(p, &colours) }
            })
        };
        let style = own.first().and_then(|n| child(*n, "style")).filter(|_| uses_style);
        let of_style = || {
            let reference = child(style?, "fillRef")?;
            let idx = num(reference, "idx").filter(|idx| *idx > 0.0)?;
            let colour = colours.inside(reference);
            let own = Colours { placeholder: colour, ..self.colours() };
            let drawn = self.theme_style("fillStyleLst", idx, |style| read_fill_element(style, &own));
            // (A picture there is the theme's own, which few have: its colour is taken.)
            drawn.filter(|fill| !matches!(fill, Fill::Picture(..) | Fill::None)).or(colour.map(Fill::Solid))
        };
        let fill = said(own).or_else(of_style).or_else(|| said(followed));
        let line = if uses_style { line_of(chain) } else { chain.iter().find_map(|n| child(child(*n, "spPr")?, "ln")) };
        let from_style = |wide: Option<f64>| {
            let reference = child(style?, "lnRef")?;
            let idx = num(reference, "idx").filter(|idx| *idx > 0.0)?;
            let (own, colour) = self.theme_line(idx, colours.inside(reference)?)?;
            Some((wide.or(own).unwrap_or(9525.0), colour))
        };
        // How wide its style's line is, for one that says its colour only: PowerPoint writes no more
        // where only the colour of an outline was changed.
        let styles_width = || {
            let idx = num(child(style?, "lnRef")?, "idx")?;
            self.theme_style("lnStyleLst", idx, |style| num(style, "w"))
        };
        let stroke = match line {
            Some(line) => {
                let width = num(line, "w");
                match read_fill(line, &colours) {
                    Some(Fill::Solid(colour) | Fill::Gradient(colour, _)) => {
                        Some((width.or_else(styles_width).unwrap_or(9525.0), colour))
                    }
                    Some(_) => None,
                    None => from_style(width),
                }
            }
            None => from_style(None),
        };
        let stroke = stroke.or_else(|| depth::contour(chain, &colours));
        let said = |shapes: &[Node]| shapes.iter().filter_map(|n| child(*n, "spPr")).find_map(|p| cast_of(p, &colours));
        let of_style = || {
            let reference = child(style?, "effectRef")?;
            let own = Colours { placeholder: colours.inside(reference), ..self.colours() };
            self.theme_style("effectStyleLst", num(reference, "idx")?, |style| cast_of(style, &own))
        };
        let cast = said(own).or_else(of_style).or_else(|| said(followed)).flatten();
        let shadow = cast.map(|cast| self.geometry.shadow(cast));
        Look {
            fill,
            of_group,
            stroke: stroke.map(|(w, color)| StrokeLook { width: self.geometry.units(w).max(1.0), color }),
            shadow,
            still: cast.is_some_and(|cast| cast.still),
        }
    }

    /// The shapes in a shape tree, in order, put through `place` (a group's change of
    /// coordinates).
    fn shapes(&mut self, tree: Node, parts: &Parts, place: Place, is_slide: bool, depth: usize) {
        if depth > MOST_GROUP_DEPTH {
            self.flag(t("notices.pptx.too_deep", "shapes inside too many groups were left out"));
            return;
        }
        for shape in tree.children().filter(Node::is_element) {
            if !self.reader.counts.goes_on() {
                return;
            }
            self.one_shape(shape, parts, place, is_slide, depth);
        }
    }

    /// The layout's and the master's shapes for a slide's placeholder, as far as they have one.
    fn inherited<'x, 'y>(
        &self,
        parts: &Parts<'x, 'y>,
        key: &PlaceholderKey,
        from_master: bool,
    ) -> impl Iterator<Item = Node<'x, 'y>> + use<'x, 'y> {
        let layout = parts.layout.and_then(|base| base.node(base.placeholders.in_layout(key)));
        let master = parts.master.filter(|_| from_master).and_then(|base| base.node(base.placeholders.in_master(key)));
        for shape in [layout, master].into_iter().flatten() {
            self.reader.counts.add(|now| &mut now.again, shape.descendants().len());
        }
        layout.into_iter().chain(master)
    }

    fn one_shape(&mut self, shape: Node, parts: &Parts, place: Place, is_slide: bool, depth: usize) {
        if !self.reader.counts.add(|now| &mut now.shapes, 1) {
            return;
        }
        match shape.tag_name().name() {
            "sp" | "pic" | "cxnSp" | "grpSp" | "graphicFrame" if hidden(shape) => {}
            "sp" => {
                let colour = shape.attribute("modelId").and_then(|id| self.diagram_words.get(id));
                self.cell_look = colour.map(|colour| Level { colour: Some(*colour), ..Level::default() });
                self.sp(shape, parts, place, is_slide);
                self.cell_look = None;
            }
            "pic" => self.pic(shape, parts, place, is_slide),
            "cxnSp" => self.line(shape, place),
            "grpSp" => {
                let mut inner = place;
                if let Some(xfrm) = child(shape, "grpSpPr").and_then(|p| child(p, "xfrm"))
                    && let Some([x, y, w, h]) = box_of(xfrm)
                    && let (Some(off), Some(ext)) = (child(xfrm, "chOff"), child(xfrm, "chExt"))
                {
                    let (ox, oy) = (num(off, "x").unwrap_or(0.0), num(off, "y").unwrap_or(0.0));
                    let (ew, eh) = (num(ext, "cx").unwrap_or(0.0), num(ext, "cy").unwrap_or(0.0));
                    let (sx, sy) = (if ew > 0.0 { w / ew } else { 1.0 }, if eh > 0.0 { h / eh } else { 1.0 });
                    let own = Place { sx, sy, tx: x - ox * sx, ty: y - oy * sy };
                    inner = Place {
                        sx: place.sx * own.sx,
                        sy: place.sy * own.sy,
                        tx: place.sx * own.tx + place.tx,
                        ty: place.sy * own.ty + place.ty,
                    };
                }
                let properties = child(shape, "grpSpPr");
                let own_fill = properties.and_then(|p| read_fill(p, &self.colours()));
                self.flag_turned_in_depth(shape);
                let around = self.group_fill.clone();
                let boxed = properties.and_then(|p| child(p, "xfrm")).and_then(box_of).unwrap_or_default();
                let area = self.geometry.rect(place.apply(boxed));
                let own_fill = own_fill.map(|mut fill| {
                    fills::turn_to_box(&mut fill, properties.and_then(|own| child(own, "gradFill")), area);
                    (fill, area)
                });
                self.group_fill = own_fill.or_else(|| around.clone());
                let from = self.objects.len();
                self.shapes(shape, parts, inner, is_slide, depth + 1);
                self.group_fill = around;
                if let Some(xfrm) = properties.and_then(|p| child(p, "xfrm"))
                    && let Some(boxed) = box_of(xfrm)
                {
                    let (turn, flip_h) = (turn_of(xfrm), flag(xfrm, "flipH") == Some(true));
                    let flip_v = flag(xfrm, "flipV") == Some(true);
                    let whole = self.geometry.rect(place.apply(boxed));
                    let middle = (whole.x + whole.w / 2.0, whole.y + whole.h / 2.0);
                    // (Groups in groups can put the middle past all numbers, and what turns about it too.)
                    let in_reach = [middle.0, middle.1].iter().all(|at| at.abs() <= 1e9);
                    if in_reach && (turn != 0.0 || flip_h || flip_v) {
                        for (at, object) in self.objects.iter_mut().enumerate().skip(from) {
                            let leaning = self.leaning.get(&at).copied().unwrap_or(0.0);
                            move_with_group(object, middle, turn, (flip_h, flip_v), leaning);
                        }
                        for (_, plot) in self.own_plots.iter_mut().filter(|(before, _)| *before > from) {
                            move_with_group(plot, middle, turn, (flip_h, flip_v), 0.0);
                        }
                    }
                }
            }
            "graphicFrame" => self.frame(shape, parts, place, depth),
            "AlternateContent" => self.alternate(shape, parts, place, is_slide, depth),
            // A group's own properties, and what programs add for themselves.
            "nvGrpSpPr" | "grpSpPr" | "extLst" => {}
            _ => self.flag(&could_not_come_in("something")),
        }
    }

    /// `mc:AlternateContent`: the choice if everything in it can be drawn, else its fallback.
    fn alternate(&mut self, content: Node, parts: &Parts, place: Place, is_slide: bool, depth: usize) {
        let simple =
            |n: Node| matches!(n.tag_name().name(), "sp" | "pic" | "cxnSp" | "grpSp") || tables::table_in(n).is_some();
        let choice = child(content, "Choice");
        // Words with an equation in them have a picture of the whole beside them.
        // A table keeps its cells, so it is only left for another table: one with pictures of the
        // equations in their cells.
        let holds_table = |n: Node| n.children().any(|n| tables::table_in(n).is_some());
        let equation = |n: Node| {
            n.descendants().any(|n| is(n, "oMath"))
                && child(content, "Fallback").is_some_and(|older| holds_table(older) || !holds_table(n))
        };
        let use_choice = choice.filter(|c| c.children().filter(Node::is_element).all(simple)).filter(|c| !equation(*c));
        // A chart is drawn from its numbers sooner than taken as the picture kept of it, if all of it
        // can be.
        let pictured = || child(content, "Fallback").and_then(|older| picture_in(older, parts)).is_some();
        if use_choice.is_none() && choice.is_some_and(|choice| self.chart_in(choice, parts, place, pictured())) {
            return;
        }
        match (use_choice, child(content, "Fallback")) {
            (Some(c), _) => self.shapes(c, parts, place, is_slide, depth + 1),
            (None, Some(f)) => {
                // What the object was, from what the newer form of it held.
                let what = if choice.is_some_and(equation) && holds_table(f) {
                    "an equation"
                } else {
                    choice.map_or("something", frame_kind)
                };
                self.flag(&came_in_as_picture(what));
                let from = self.objects.len();
                let letters = std::mem::take(&mut self.letters);
                self.shapes(f, parts, place, is_slide, depth + 1);
                // What the older form itself left out, or drew as a picture, is settled already.
                let settled = std::mem::replace(&mut self.letters, letters);
                for (letter, times) in &settled {
                    *self.letters.entry(*letter).or_default() += times;
                }
                if let Some(choice) = choice {
                    // What didn't come in as words is in the picture, if there is one. What the
                    // newer form doesn't say isn't missed in its place.
                    let pictured = self.objects.iter().skip(from).any(|o| matches!(o.kind, ObjectKind::Image { .. }));
                    let mut drawn = settled;
                    count_words(choice, 1, &mut drawn);
                    for object in self.objects.iter().skip(from) {
                        if let ObjectKind::Text { text, .. } = &object.kind {
                            count_letters(text, -1, &mut drawn);
                        }
                    }
                    for (letter, times) in drawn.into_iter().filter(|(_, times)| pictured || *times < 0) {
                        *self.letters.entry(letter).or_default() -= times;
                    }
                }
            }
            (None, None) => self.flag(&could_not_come_in("something")),
        }
    }

    /// A diagram, from the shapes the file keeps of how it was last drawn, or else its points
    /// in boxes. False when the file has neither.
    fn diagram(&mut self, frame: Node, boxed: [f64; 4], parts: &Parts, place: Place, depth: usize) -> bool {
        if self.in_diagram {
            return false;
        }
        self.diagram_turned = !stands_upright(frame);
        let came = self.diagram_standing(frame, boxed, parts, place, depth);
        self.diagram_turned = false;
        came
    }

    /// Whether a laid out diagram, some of whose shapes couldn't be drawn, can still be read: all its
    /// shapes with words are among the objects from here on, each with what its words stand on, and what
    /// isn't there is neither behind any words nor a line that joins the points.
    fn words_stand_on(&self, tree: Node, from: usize) -> bool {
        let there = |name: &str, words: bool| {
            let its = |object: &&Object| object.name == name;
            let mut its = self.objects.iter().skip(from).filter(its);
            its.any(|object| matches!(object.kind, ObjectKind::Text { .. }) == words)
        };
        let meets = |a: [f64; 4], b: [f64; 4]| (0..2).all(|at| a[at] < b[at] + b[at + 2] && b[at] < a[at] + a[at + 2]);
        // (One that is turned reaches at most as far as its corners do.)
        let reach = |xfrm: Node| {
            let [x, y, w, h] = box_of(xfrm)?;
            let far = w.hypot(h);
            let turned = turn_of(xfrm) != 0.0;
            Some(if turned { [x + (w - far) / 2.0, y + (h - far) / 2.0, far, far] } else { [x, y, w, h] })
        };
        let shapes: Vec<Node> = children(tree, "sp").collect();
        shapes.iter().enumerate().all(|(nth, shape)| {
            let name = name_of(*shape);
            if name.starts_with(diagrams::WORDED) {
                return there(&name, true) && there(&name, false);
            }
            if !name.starts_with(diagrams::PLAIN) || there(&name, false) {
                return true;
            }
            let line = child(*shape, "spPr").is_none_or(|own| child(own, "custGeom").is_some());
            let Some(missing) = xfrm_of(*shape).and_then(reach).filter(|_| !line) else { return false };
            let mut words = shapes[nth + 1..].iter().filter_map(|over| child(*over, "txXfrm"));
            !words.any(|words| reach(words).is_none_or(|words| meets(words, missing)))
        })
    }

    fn diagram_standing(&mut self, frame: Node, boxed: [f64; 4], parts: &Parts, place: Place, depth: usize) -> bool {
        let reader = self.reader;
        let part = |id: &str, kind: &str| parts.rels.get(id).filter(|(k, _)| k == kind).map(|(_, path)| path.as_str());
        let ids = frame.descendants().find(|n| is(*n, "relIds"));
        let data_path = ids.and_then(|ids| r_attr(ids, "dm")).and_then(|id| part(id, "diagramData"));
        let Some((data_path, data)) = data_path.and_then(|path| Some((path, reader.doc(path)?))) else {
            return false;
        };
        let points = diagram_words(&data);
        let lines: Vec<&String> = points.iter().flat_map(|point| &point.lines).collect();
        lines.iter().for_each(|line| count_letters(line, 1, &mut self.letters));
        // Words on what joins the points, such as an arrow, which only the drawing shows.
        let joints = children(data.root_element(), "ptLst")
            .flat_map(|list| children(list, "pt"))
            .filter(|point| matches!(point.attribute("type"), Some("parTrans" | "sibTrans")));
        for paragraph in joints.filter_map(|point| child(point, "t")).flat_map(|words| children(words, "p")) {
            count_letters(&paragraph_words(paragraph), 1, &mut self.letters);
        }
        // What the whole of it stands on, behind its shapes or words.
        let background = self.objects.len();
        self.diagram_background(&data, data_path, &name_of(frame), self.geometry.rect(place.apply(boxed)));
        let from = self.objects.len();
        let colours = ids.and_then(|ids| r_attr(ids, "cs")).and_then(|id| part(id, "diagramColors"));
        // The data says which of the slide's drawings is this diagram's.
        let drawn = data
            .descendants()
            .find(|n| is(*n, "dataModelExt"))
            .and_then(|n| n.attribute("relId"))
            .and_then(|id| part(id, "diagramDrawing"));
        if let Some(path) = drawn
            && let Some(drawing) = reader.doc(path)
            && let Some(tree) = tree_of(&drawing)
        {
            let rels = reader.rels(path);
            let own = Parts {
                rels: &rels,
                default_style: parts.default_style,
                master_styles: None,
                layout: None,
                master: None,
            };
            // The drawing starts at the frame's corner.
            let [x, y, ..] = place.apply(boxed);
            if let Some(colours) = colours.and_then(|path| reader.doc(path)) {
                self.diagram_words = self.diagram_word_colours(&data, &colours);
            }
            self.in_diagram = true;
            self.shapes(tree, &own, Place { tx: x, ty: y, ..place }, false, depth);
            self.in_diagram = false;
            self.diagram_words.clear();
        }
        let name = name_of(frame);
        for object in self.objects.iter_mut().skip(from).filter(|object| object.name.is_empty()) {
            object.name.clone_from(&name);
        }
        let has_words = |object: &Object| matches!(&object.kind, ObjectKind::Text { .. });
        if self.objects.iter().skip(from).any(has_words) {
            return true;
        }
        if lines.is_empty() {
            if self.objects.len() == from {
                self.keep_objects(background);
            }
            return self.objects.len() > from;
        }
        // Each line and break is written out below, far longer than it is here: they are counted
        // first.
        let breaks: usize = lines.iter().map(|line| 1 + line.matches('\n').count()).sum();
        let bytes: usize = lines.iter().map(|line| line.len()).sum();
        if breaks > MOST_DIAGRAM_LINES
            || !reader.counts.add(|now| &mut now.runs, breaks)
            || !reader.counts.add(|now| &mut now.text, bytes)
        {
            return false;
        }
        // (What a drawing without words has is behind them.)
        self.keep_objects(from);
        let colours = colours.and_then(|path| reader.doc(path));
        let other = |id: &str, kind| ids.and_then(|ids| r_attr(ids, id)).and_then(|id| part(id, kind));
        let layout = other("lo", "diagramLayout").and_then(|path| reader.doc(path));
        let style = other("qs", "diagramQuickStyle").and_then(|path| reader.doc(path));
        let whole = place.apply(boxed);
        let laid_out = layout.as_deref().and_then(|layout| {
            let of = DiagramParts { data: &data, layout, colours: colours.as_deref(), style: style.as_deref() };
            self.diagram_laid_out(&of, parts, (whole[2], whole[3]))
        });
        if let Some((drawing, proven)) = laid_out
            && let Some(drawing) = parse(&drawing)
            && let Some(tree) = tree_of(&drawing)
        {
            let rels = reader.rels(data_path);
            let own = Parts { rels: &rels, master_styles: None, layout: None, master: None, ..*parts };
            let marks = std::mem::take(&mut self.flags);
            self.in_diagram = true;
            self.shapes(tree, &own, Place { sx: 1.0, sy: 1.0, tx: whole[0], ty: whole[1] }, false, depth);
            self.in_diagram = false;
            let found = std::mem::replace(&mut self.flags, marks);
            let undrawn = t("notices.pptx.shape_not_drawn", "a shape couldn't be drawn");
            // (An arrow between them that we can't draw is said. Words need the shape they stand on.)
            let sound = found.is_empty() || found.iter().all(|why| *why == undrawn) && self.words_stand_on(tree, from);
            if sound {
                found.iter().for_each(|why| self.flag(why));
                for object in self.objects.iter_mut().skip(from) {
                    object.name.clone_from(&name);
                }
                if !proven {
                    self.flag(t("notices.pptx.diagram_form", "a diagram may look a little different"));
                }
                return true;
            }
            // (A shape of it couldn't be drawn.)
            self.keep_objects(from);
        }
        if !self.diagram_in_boxes(&data, colours.as_deref(), &points, parts, &name, whole) {
            return false;
        }
        self.flag(t("notices.pptx.diagram_boxes", "a diagram's points came in as boxes, not in its own form"));
        true
    }

    /// A chart, table, diagram or embedded object: a table as its cells, a diagram as its drawing, a
    /// chart from its numbers, and what can't be read as its picture if the file keeps one.
    fn frame(&mut self, frame: Node, parts: &Parts, place: Place, depth: usize) {
        let what = frame_kind(frame);
        let Some(boxed) = child(frame, "xfrm").and_then(box_of) else {
            self.flag(&could_not_come_in(what));
            return;
        };
        if tables::table_in(frame).is_some_and(|table| self.table(frame, table, boxed, parts, place)) {
            return;
        }
        if what == "a diagram" && self.diagram(frame, boxed, parts, place, depth) {
            return;
        }
        // (The picture kept of an embedded object. One in a table's cell isn't the table's.)
        let embed = if what == "a table" { None } else { picture_in(frame, parts) };
        if what == "a chart" && self.chart(frame, boxed, parts, place, embed.is_some()).is_some() {
            return;
        }
        if what == "an embedded object" && self.kept_picture(frame, boxed, parts, place) {
            count_words(frame, -1, &mut self.letters);
            return;
        }
        let rect = self.geometry.rect(place.apply(boxed));
        match embed.and_then(|path| self.picture_object(what, rect, &path, WHOLE)) {
            Some(object) => {
                self.put(object);
                self.flag(&came_in_as_picture(what));
                count_words(frame, -1, &mut self.letters);
            }
            None => self.flag(&could_not_come_in(what)),
        }
    }

    fn pic(&mut self, shape: Node, parts: &Parts, place: Place, is_slide: bool) {
        let key = placeholder_of(shape);
        let mut chain = vec![shape];
        if is_slide && let Some(key) = &key {
            chain.extend(self.inherited(parts, key, false));
        }
        let Some(boxed) = chain.iter().find_map(|n| xfrm_of(*n).and_then(box_of)) else {
            self.flag(t("notices.pptx.picture_no_place", "a picture has no place on its slide"));
            return;
        };
        self.flag_turned_in_depth(shape);
        let rect = self.geometry.rect(place.apply_turned(boxed, xfrm_of(shape).map_or(0.0, turn_of)));
        let fill = child(shape, "blipFill");
        let path = fill
            .and_then(|f| child(f, "blip"))
            .and_then(svg::picture_id)
            .and_then(|id| parts.rels.get(id))
            .map(|(_, p)| p.clone());
        let how = fill.map_or(WHOLE, |fill| shown(fill, &self.colours()));
        let name = name_of(shape);
        let (video, starts) = self.video_object(shape, parts, &name, rect, how).unzip();
        if video.is_none() && videos::media_of(shape).is_some() {
            self.flag(t("notices.pptx.media_left_out", "embedded sound or video didn't come in"));
        }
        // A picture's box with nothing in it, which shows nothing.
        if let Some(blip) = fill.and_then(|f| child(f, "blip"))
            && video.is_none()
            && !blip.descendants().any(|n| r_attr(n, "embed").or_else(|| r_attr(n, "link")).is_some())
        {
            return;
        }
        let picture = path.as_ref().and_then(|p| self.reader.media(p));
        let cleared = picture_colours::clears(&how.colours) || leaves_room(how.crop);
        let solid = video.is_some() || picture.is_some_and(|(b, _)| has_no_clear_dots(&b)) && !cleared;
        // What a video that waits for a click lies over until then.
        let still = (starts == Some(videos::Starts::AtClick))
            .then(|| self.picture(path.as_ref()?, None, &how.colours))
            .flatten();
        // (Colours can be laid over a picture, not over one that moves.)
        if video.is_some() && overlays::overlay_of(&chain).is_some() {
            self.flag_colours();
        }
        let Some(mut object) = video.or_else(|| self.coloured_picture(&chain, &name, rect, path.as_ref()?, how)) else {
            self.flag(t("notices.pptx.picture_unread", "a picture couldn't be read"));
            return;
        };
        object.rotation = turn_seen(shape);
        if let Some(own) = xfrm_of(shape) {
            object.flip_h = flag(own, "flipH") == Some(true);
            object.flip_v = flag(own, "flipV") == Some(true);
        }
        let look = self.look(&[shape], false);
        if look.still && child(shape, "spPr").map_or(0.0, depth::turned_by_camera) != 0.0 {
            self.flag_flat();
        }
        // (Ours is the shadow of the whole box, which one with clear parts doesn't fill.)
        (object.stroke, object.shadow) = (look.stroke, look.shadow.filter(|_| solid));
        // The colour a picture with clear parts lies on. (A faint one would have it as faint as itself.)
        if !solid && object.opacity >= 1.0 {
            let shadow = look.shadow_of_fill();
            let own = child(shape, "spPr").filter(|own| read_fill(*own, &self.colours()).is_some());
            let turned = (object.rotation, object.flip_h, object.flip_v);
            match look.fill.map(|fill| self.settled(shape, own, fill, rect, turned)) {
                Some(Fill::Solid(colour)) => (object.fill, object.shadow) = (Some(colour), shadow),
                Some(Fill::Gradient(from, gradient)) => {
                    (object.fill, object.gradient, object.shadow) = (Some(from), Some(gradient), shadow);
                }
                _ => {}
            }
        }
        let line = self.line_look(&[shape], object.stroke.as_ref());
        if !self.cut_picture(&mut object, form_of(&chain), rect, (boxed[2], boxed[3])) {
            self.flag(t("notices.pptx.picture_not_cut", "a picture isn't cut to its shape"));
        }
        fills::give_line_look(&mut object, &line);
        if starts == Some(videos::Starts::AtClick) {
            let clicks = (self.clicks_are_videos(shape), self.starts_in_order(shape));
            object = self.start_at_a_click(object, still, look.still, clicks);
        }
        if !solid && object.fill.is_none() {
            self.see_through.insert(self.objects.len(), path.filter(|_| !cleared));
        }
        self.put_shadowed(object, look.still);
    }

    /// A shape's fill as it is in this box, turned and mirrored so ([`fills::settled`]). `filled_by` is
    /// what says the fill; without one it is the shape's style.
    fn settled(
        &self,
        shape: Node,
        filled_by: Option<Node>,
        fill: Fill,
        frame: SlideRect,
        turned: (f32, bool, bool),
    ) -> Fill {
        if !matches!(fill, Fill::Gradient(..)) {
            return fill;
        }
        // (A camera turns all of what is seen, its colours too.)
        let turned = (xfrm_of(shape).map_or(0.0, turn_of), turned.1, turned.2);
        let settled = |gradient: Node| Some(fills::settled(&fill, gradient, frame, turned));
        let settled = match filled_by {
            Some(own) => child(own, "gradFill").and_then(settled),
            None => child(shape, "style")
                .and_then(|style| num(child(style, "fillRef")?, "idx"))
                .and_then(|idx| self.theme_style("fillStyleLst", idx, settled)),
        };
        settled.unwrap_or(fill)
    }

    fn flag_colours(&mut self) {
        self.flag(t("notices.pptx.picture_colours", "the colours over a picture didn't come in"));
    }

    /// Cuts a picture to a form, for a box of this size in the file's own units: to one of the masks
    /// a picture has, else to an outline. False where it can't be, and the picture stays whole.
    fn cut_picture(&mut self, object: &mut Object, form: Option<Node>, frame: SlideRect, size: (f64, f64)) -> bool {
        let (custom, drawn) = drawn_as(form);
        let preset = form.and_then(|form| form.attribute("prst")).unwrap_or("rect");
        let corner = (preset == "roundRect").then(|| corner_of(form));
        if let Some(mask) = cut_to(preset, corner, frame) {
            object.kind.set_image_mask(mask, corner);
            return true;
        }
        if drawn == Some(Shape::Rectangle) {
            return true;
        }
        // (One in several parts is filled with the picture part by part, which we don't do.)
        let parts = |outline: &sp_model::Outline| {
            outline.paths().iter().filter(|path| path.fill != sp_model::PathFill::None).count()
        };
        object.outline = custom
            .and_then(|form| self.outline_or_guess(form, size))
            .or_else(|| crate::pptx_outline::of_shape(drawn?))
            .filter(|outline| parts(outline) == 1);
        object.outline.is_some()
    }

    /// An outline a shape has of its own (`custGeom`) or by its name, for a shape of this size in the file's own
    /// units. `None` when it can't be drawn, or the slide or the deck has had too many.
    fn own_outline(&self, form: Node, size: (f64, f64)) -> Option<sp_model::Outline> {
        let counts = self.reader.counts;
        // (A placeholder's is the layout's, read again for each slide's.)
        let formulas = form.descendants().filter(|n| is(*n, "gd")).count() + forms::formulas(form) / FORMULA_NODES;
        if !counts.add(|now| &mut now.again, form.descendants().len() + FORMULA_NODES * formulas) {
            return None;
        }
        let read = if is(form, "custGeom") { crate::pptx_outline::custom } else { forms::outline };
        let outline = read(form, size)?;
        self.steps_fit(steps_of(&outline)).then_some(outline)
    }

    /// Counts the steps of outlines to be drawn, if the slide and the deck have room for them.
    fn steps_fit(&self, steps: usize) -> bool {
        let counts = self.reader.counts;
        let (on_slide, in_deck) = (self.steps.get() + steps, counts.now.get().steps + steps);
        if on_slide > MOST_SLIDE_STEPS || in_deck > counts.most.steps {
            return false;
        }
        self.steps.set(on_slide);
        counts.add(|now| &mut now.steps, steps)
    }

    /// The same, and a form that may look a little different from the real one is marked.
    fn outline_or_guess(&mut self, form: Node, size: (f64, f64)) -> Option<sp_model::Outline> {
        let outline = self.own_outline(form, size)?;
        // (One seen from a side is marked as that.)
        let solid = forms::has_depth(form) && !form.parent().is_some_and(depth::seen_from_a_side);
        if forms::is_a_guess(form, size) || solid {
            self.flag(t("notices.pptx.shape_nearly", "a shape may look a little different"));
        }
        Some(outline)
    }

    /// A connector or line: a thin box, turned, or with an outline where it isn't one plain
    /// straight line.
    fn line(&mut self, shape: Node, place: Place) {
        let Some(xfrm) = xfrm_of(shape) else { return };
        let Some(boxed) = box_of(xfrm) else { return };
        let own = self.look(&[shape], true);
        let (Some(mut stroke), shadow, still) = (own.stroke, own.shadow_of_line(), own.still) else { return };
        let area = self.geometry.rect(place.apply(boxed));
        let (flip_h, flip_v) = (flag(xfrm, "flipH") == Some(true), flag(xfrm, "flipV") == Some(true));
        let mut look = self.line_look(&[shape], Some(&stroke));
        let form = child(shape, "spPr").and_then(|p| child(p, "prstGeom"));
        let bent = form.and_then(|form| form.attribute("prst")).is_some_and(|name| {
            (name.starts_with("bentConnector") || name.starts_with("curvedConnector")) && !name.ends_with('1')
        });
        if bent && let Some(outline) = form.and_then(|form| crate::pptx_outline::connector(form, (boxed[2], boxed[3])))
        {
            let mut object = base_object(&name_of(shape), area);
            (object.stroke, object.rotation) = (Some(stroke), turn_of(xfrm));
            (object.flip_h, object.flip_v) = (flip_h, flip_v);
            object.outline = Some(outline.with_look(look));
            object.shadow = shadow;
            self.put_shadowed(object, still);
            return;
        }
        let (dx, dy) = (f64::from(area.w), f64::from(area.h));
        let length = dx.hypot(dy).max(1.0);
        let mut angle = dy.atan2(dx).to_degrees();
        if flip_h != flip_v {
            angle = -angle;
        }
        let gradient = look.gradient.take();
        // (Its corners, however drawn, are none.)
        look.join = sp_model::LineJoin::default();
        // Plain, it is the same from either end.
        let plain = look == sp_model::LineLook::default();
        if flip_h && !(plain && gradient.is_none()) {
            angle += 180.0;
        }
        // (With an outline the line itself is what an older version shows, in a box of no height.)
        let high = if plain { stroke.width } else { 0.0 };
        let (mx, my) = (f64::from(area.x) + dx / 2.0, f64::from(area.y) + dy / 2.0);
        let frame = SlideRect {
            x: (mx - length / 2.0) as f32,
            y: (my - f64::from(high) / 2.0) as f32,
            w: length as f32,
            h: high,
        };
        let mut object = base_object(&name_of(shape), frame);
        // A gradient runs over the shape the line is drawn across, not along the line.
        let gradient = gradient.and_then(|gradient| {
            let half = stroke.width / 2.0;
            let whole = SlideRect { x: -half, y: -half, w: area.w + stroke.width, h: area.h + stroke.width };
            let own = SlideRect { x: (area.w - frame.w) / 2.0, y: (area.h - high) / 2.0, ..frame };
            object.rotation = area.h.atan2(area.w).to_degrees();
            match fills::part_of(stroke.color, &gradient, whole, &object, own) {
                Fill::Gradient(from, gradient) => {
                    stroke.color = from;
                    Some(gradient)
                }
                Fill::Solid(colour) => {
                    stroke.color = colour;
                    None
                }
                _ => None,
            }
        });
        if plain {
            (object.fill, object.gradient) = (Some(stroke.color), gradient);
        } else {
            use sp_model::OutlineStep::{Line, Move};
            let steps = vec![Move([0.0, 0.0]), Line([1.0, 0.0])];
            let across = sp_model::OutlinePath { steps, fill: sp_model::PathFill::None, line: true };
            look.gradient = gradient;
            object.stroke = Some(stroke);
            object.outline = sp_model::Outline::new(vec![across]).map(|outline| outline.with_look(look));
        }
        // Ours is turned to run along the line, which its shadow isn't: it falls as from the shape,
        // mirrored as that is. (One that stays is turned back later, by all of it.)
        object.shadow = shadow.map(|cast| {
            let over = if flip_h { 180.0 - cast.angle } else { cast.angle };
            let down = if flip_v { -over } else { over };
            Shadow { angle: if still { cast.angle } else { (down + angle as f32).rem_euclid(360.0) }, ..cast }
        });
        object.rotation = (angle as f32 + turn_of(xfrm)) % 360.0;
        self.put_shadowed(object, still);
    }

    fn sp(&mut self, shape: Node, parts: &Parts, place: Place, is_slide: bool) {
        let key = placeholder_of(shape);
        if number_or_date(shape) {
            return;
        }
        // A line may be written as a shape. (With words it is one.)
        if key.is_none() && is_line(shape) && !has_words(shape) {
            self.line(shape, place);
            return;
        }
        self.flag_turned_in_depth(shape);
        // The shape, then the layout's and the master's for the same placeholder.
        let mut chain = vec![shape];
        if let Some(key) = &key
            && is_slide
        {
            chain.extend(self.inherited(parts, key, true));
        }
        let Some(boxed) = chain.iter().find_map(|n| xfrm_of(*n).and_then(box_of)) else { return };
        let frame = self.geometry.rect(place.apply_turned(boxed, xfrm_of(shape).map_or(0.0, turn_of)));
        let own_xfrm = xfrm_of(shape);
        let rotation = turn_seen(shape);
        let flip_h = own_xfrm.and_then(|x| flag(x, "flipH")) == Some(true);
        let flip_v = own_xfrm.and_then(|x| flag(x, "flipV")) == Some(true);
        let form = form_of(&chain);
        let preset = form.and_then(|form| form.attribute("prst")).unwrap_or("rect");
        let (custom, drawn) = drawn_as(form);
        let corner = (preset == "roundRect").then(|| corner_of(form));
        let text_box = key.is_some()
            || child(shape, "nvSpPr").and_then(|n| child(n, "cNvSpPr")).and_then(|c| flag(c, "txBox")) == Some(true);
        let mut look = self.look(&chain, true);
        // (Its own style goes over what the layout and the master say.)
        let styled = style_says(shape, "fillRef");
        let mut as_behind = chain.iter().find_map(|n| {
            let own = child(*n, "spPr").and_then(|p| read_fill(p, &self.colours())).map(|_| false);
            own.or_else(|| flag(*n, "useBgFill").filter(|as_behind| *as_behind)).or(styled.then_some(false))
        });
        // One left empty that looks as its layout has it isn't shown, wherever the slide puts it. (One the
        // slide gives a look is, with all of it. A blank typed in it, or a second line, is something in it.)
        let typed = |n: Node| match n.tag_name().name() {
            "t" => n.text().is_some_and(|text| !text.is_empty()),
            name => matches!(name, "br" | "fld"),
        };
        let paragraphs = child(shape, "txBody").map_or(0, |body| children(body, "p").count());
        let given = child(shape, "spPr").is_some_and(|own| {
            let place = |n: Node| matches!(n.tag_name().name(), "xfrm" | "prstGeom" | "custGeom" | "extLst");
            own.children().any(|n| n.is_element() && !place(n))
        }) || styled
            || style_says(shape, "lnRef");
        if key.is_some()
            && !given
            && flag(shape, "useBgFill") != Some(true)
            && paragraphs < 2
            && !shape.descendants().any(typed)
        {
            (look.fill, look.stroke, as_behind) = (None, None, None);
        }
        let mut from_behind = None;
        if as_behind == Some(true) {
            let part = self.picture_behind(shape, frame);
            look.fill = match &self.behind {
                Some(Fill::Picture(..)) if part.is_some() => {
                    let (fill, from) = part.unzip();
                    from_behind = from;
                    fill
                }
                Some(Fill::Picture(..)) => {
                    self.flag(t("notices.pptx.shape_not_drawn", "a shape couldn't be drawn"));
                    // (Its words don't cast its shadow: it has a fill, which we don't draw.)
                    look.shadow = None;
                    Some(Fill::None)
                }
                other => other.clone(),
            };
        }
        let filled_by = chain
            .iter()
            .take(if styled { 1 } else { chain.len() })
            .filter_map(|n| child(*n, "spPr"))
            .find(|own| child(*own, "grpFill").is_some() || read_fill(*own, &self.colours()).is_some());
        if as_behind != Some(true) {
            look.fill =
                look.fill.take().map(|fill| self.settled(shape, filled_by, fill, frame, (rotation, flip_h, flip_v)));
        }
        if look.of_group
            && let Some(fill) = look.fill.take()
        {
            let mut own = base_object("", frame);
            (own.rotation, own.flip_h, own.flip_v) = (rotation, flip_h, flip_v);
            look.fill = Some(self.part_of_groups(fill, &own, frame));
        }
        let edge = self.line_look(&chain, look.stroke.as_ref());
        let first = self.objects.len();
        let name = name_of(shape);
        let split = |look: &Look| match &look.fill {
            Some(Fill::Solid(c)) => (Some(*c), None),
            Some(Fill::Gradient(from, g)) => (Some(*from), Some(g.clone())),
            _ => (None, None),
        };
        let visible = split(&look).0.is_some() || look.stroke.is_some();
        let (mut box_fill, mut box_gradient, mut box_stroke) = (None, None, None);
        let mut filled = false;
        // A fill of small dots, unless the shape has it from its group or the theme.
        let pattern =
            filled_by.and_then(|own| picture_colours::pattern(own, &self.colours())).filter(|_| look.fill.is_some());
        let patterned = pattern.and_then(|pattern| {
            let solid = pattern.1.a == 255 && pattern.2.a == 255;
            self.pattern_object(&name, frame, pattern).map(|object| (Some(object), solid))
        });
        let picture = if patterned.is_some() {
            patterned
        } else if let Some(Fill::Picture(id, shown)) = &look.fill {
            // A shape filled with a picture: the picture, in the shape's box.
            let own =
                child(shape, "spPr").is_some_and(|p| child(p, "blipFill").or_else(|| child(p, "grpFill")).is_some());
            // (One taken from the layout or the master is among that part's links.)
            let from = chain
                .iter()
                .find(|n| child(**n, "spPr").is_some_and(|p| child(p, "blipFill").is_some()))
                .and_then(|n| {
                    let its = |base: &&Base| base.document.as_deref().is_some_and(|d| std::ptr::eq(d, n.document()));
                    [parts.layout, parts.master].into_iter().flatten().find(its)
                })
                .filter(|_| !own);
            let path = from_behind.as_deref().or_else(|| {
                let (_, path) = from.map_or(parts.rels, |base| &base.rels).get(id)?;
                Some(path)
            });
            let solid = path.and_then(|p| self.reader.media(p)).is_some_and(|(b, _)| has_no_clear_dots(&b))
                && !picture_colours::clears(&shown.colours)
                && !leaves_room(shown.crop);
            Some((path.and_then(|path| self.coloured_picture(&chain, &name, frame, path, *shown)), solid))
        } else {
            None
        };
        if let Some((object, solid)) = picture {
            match object {
                Some(mut object) => {
                    filled = true;
                    object.stroke = look.stroke;
                    object.shadow = look.shadow.filter(|_| solid);
                    let cut = self.cut_picture(&mut object, form, frame, (boxed[2], boxed[3]));
                    fills::give_line_look(&mut object, &edge);
                    object.rotation = rotation;
                    object.flip_h = flip_h;
                    object.flip_v = flip_v;
                    self.put_shadowed(object, look.still);
                    if !cut {
                        self.flag(t("notices.pptx.shape_not_drawn", "a shape couldn't be drawn"));
                    }
                }
                None => self.flag(t("notices.pptx.picture_unread", "a picture couldn't be read")),
            }
        }
        let outline =
            custom.filter(|_| visible && !filled).and_then(|form| self.outline_or_guess(form, (boxed[2], boxed[3])));
        // (An older version, which knows no outlines, draws the box it stands in.)
        let drawn = drawn.or(outline.as_ref().map(|_| Shape::Rectangle));
        if filled {
            // The picture has the shape's outline too.
        } else if text_box && outline.is_none() && (drawn == Some(Shape::Rectangle) || drawn.is_none()) {
            // A box: its fill and line go on the text itself. (Of another form, that is seen.)
            if visible && drawn.is_none() {
                self.flag(t("notices.pptx.shape_not_drawn", "a shape couldn't be drawn"));
            }
            (box_fill, box_gradient) = split(&look);
            box_stroke = look.stroke;
        } else if visible {
            match drawn {
                Some(kind) => {
                    let mut object = base_object(&name, frame);
                    (object.fill, object.gradient) = split(&look);
                    object.stroke = look.stroke;
                    object.shadow = look.shadow_of_fill();
                    object.rotation = rotation;
                    object.flip_h = flip_h;
                    object.flip_v = flip_v;
                    object.kind = ObjectKind::Shape { shape: kind, corner };
                    // (What is only a line has no fill to choose in the editor.)
                    let filled = |outline: &sp_model::Outline| {
                        outline.paths().iter().any(|path| path.fill != sp_model::PathFill::None)
                    };
                    if outline.as_ref().is_some_and(|outline| !filled(outline)) {
                        (object.fill, object.gradient) = (None, None);
                    }
                    // (Without a fill, an outline of its own casts that of its line, not of its box.)
                    if outline.is_some() && object.fill.is_none() {
                        object.shadow = look.shadow_of_line();
                    }
                    object.outline = outline;
                    fills::give_line_look(&mut object, &edge);
                    self.put_shadowed(object, look.still);
                }
                None => self.flag(t("notices.pptx.shape_not_drawn", "a shape couldn't be drawn")),
            }
        }
        // In a diagram's drawing the words have a box of their own, turned further than the shape.
        // It is given where it comes to stand, with the shape already turned.
        let (words_in, words_turn) = child(shape, "txXfrm")
            .and_then(|own| Some((self.geometry.rect(place.apply(box_of(own)?)), turn_of(own))))
            .unwrap_or((frame, 0.0));
        // The words may be turned further in their box, or written down or up its side.
        let said = |name: &str| {
            chain.iter().find_map(|n| child(*n, "txBody").and_then(|b| child(b, "bodyPr"))?.attribute(name))
        };
        let side = written_on_side(said("vert"));
        let further = said("rot")
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.abs() <= LARGEST_NUMBER)
            .map_or(0.0, |v| (v / 60_000.0) as f32);
        let by_camera =
            child(shape, "txBody").and_then(|body| child(body, "bodyPr")).map_or(0.0, depth::turned_by_camera);
        let has_camera = by_camera != 0.0 || child(shape, "spPr").map_or(0.0, depth::turned_by_camera) != 0.0;
        if has_camera && (look.still || self.diagram_turned) {
            self.flag_flat();
        }
        let leaning = words_turn + further + side;
        let words_turn = (rotation + leaning + if flip_v { 180.0 } else { 0.0 }) % 360.0;
        let words_in = if side == 0.0 { words_in } else { on_its_side(words_in) };
        if let Some(words) = self.text(&chain, key.as_ref(), parts, words_in) {
            let Words { object: mut text, still: words_still, unbroken, line_of } = words;
            if has_camera && words_still {
                self.flag_flat();
            }
            let above = lines::empty_above(&text);
            let form = words_in_form(&chain, frame);
            if let ObjectKind::Text { style, .. } = &mut text.kind {
                let more = |margins: [f32; 4]| std::array::from_fn(|at| margins[at] + form[at]);
                style.margins = style.margins.map(|margins| margins_on_side(more(margins), side));
            }
            let bent = self.bend_words(&chain, &mut text, form, side != 0.0);
            let unbroken = if bent {
                false
            } else {
                self.reader.leave_out_lines_that_only_shrink(&mut text);
                self.reader.keep_the_size_of_words_that_fit(&mut text);
                unbroken
            };
            let (mut leaning, mut words_turn) = (leaning, words_turn);
            let turned = if by_camera == 0.0 {
                None
            } else {
                text.rotation = words_turn;
                // (Bent words have their middle elsewhere.)
                let turned = if bent { None } else { self.turned_about_the_words(&text, by_camera, unbroken) };
                if turned.is_none() {
                    self.flag_flat();
                }
                turned
            };
            if turned.is_some() {
                leaning += by_camera;
                words_turn = (words_turn + by_camera) % 360.0;
            }
            // How wide the longest line is on one row.
            let line = unbroken.then(|| self.reader.longest_line(&text)).flatten().unwrap_or(0.0);
            let sides = match &text.kind {
                ObjectKind::Text { style, .. } => style.margins.map_or(0.0, |[left, _, right, _]| left + right),
                _ => 0.0,
            };
            let need = line + sides;
            // (A filled box the words fit but for a hair, as with nearly the same typeface, grows by
            // that. Else the words get a box of their own, a little wider for another typeface.)
            let runs_over = line > 0.0 && need > words_in.w * 1.02 + 0.5;
            let grows = (box_fill.is_some() || box_stroke.is_some()) && !runs_over;
            let wide = if grows { need + 1.0 } else { line * 1.03 + sides };
            let unbroken = Some(wide).filter(|wide| line > 0.0 && *wide > words_in.w);
            // The box stands as it is, whichever way its words are turned in it. (One of a single
            // colour looks the same turned with words that run down its side or upside down.)
            // (One whose words may run past it stays as wide as it is, and they get a wider one.)
            let boxed = box_fill.is_some() || box_stroke.is_some();
            if boxed
                && (runs_over
                    || turned.is_some()
                    || (leaning - side) % 180.0 != 0.0
                    || (leaning % 360.0 != 0.0 && (box_gradient.is_some() || edge.gradient.is_some())))
            {
                let mut object = base_object(&name, frame);
                (object.fill, object.gradient) = (box_fill.take(), box_gradient.take());
                object.stroke = box_stroke.take();
                fills::give_line_look(&mut object, &edge);
                object.shadow = look.shadow_of_fill();
                (object.rotation, object.flip_h, object.flip_v) = (rotation, flip_h, flip_v);
                self.put_shadowed(object, look.still);
            }
            let left_out = above - lines::empty_above(&text);
            let line_of = line_of.get(left_out..).unwrap_or_default();
            self.paragraphs.insert(self.objects.len(), clicks::paragraphs_here(&text, line_of));
            let unbroken = unbroken.filter(|_| turned.is_none());
            if let Some(turned) = turned {
                text = turned;
            }
            text.name = name;
            text.rotation = words_turn;
            text.fill = box_fill;
            text.gradient = box_gradient;
            text.stroke = box_stroke;
            fills::give_line_look(&mut text, &edge);
            if leaning != 0.0 {
                self.leaning.insert(self.objects.len(), leaning);
            }
            if let Some(wide) = unbroken {
                self.unbroken.insert(self.objects.len(), wide);
            }
            let mut still = words_still;
            if box_fill.is_some() {
                text.shadow = look.shadow_of_fill();
                still = if text.shadow.is_some() { look.still } else { words_still };
            } else if let Some(cast) =
                look.shadow.filter(|_| look.fill.as_ref().is_none_or(|fill| matches!(fill, Fill::None)))
                && let ObjectKind::Text { style, .. } = &mut text.kind
                && style.shadow != Some(true)
            {
                // What has no fill casts the shadow of its words.
                (style.shadow, style.shadow_look) = (Some(true), Some(cast));
                still = look.still;
            }
            self.put_shadowed(text, still);
        } else if box_fill.is_some() || box_stroke.is_some() {
            // Without words there is still the box.
            let mut object = base_object(&name, frame);
            (object.fill, object.gradient, object.stroke) = (box_fill, box_gradient, box_stroke);
            fills::give_line_look(&mut object, &edge);
            object.shadow = look.shadow_of_fill();
            (object.rotation, object.flip_h, object.flip_v) = (rotation, flip_h, flip_v);
            self.put_shadowed(object, look.still);
        }
        if as_behind == Some(true) {
            self.as_behind.extend((first..self.objects.len()).filter(|at| self.objects[*at].gradient.is_some()));
        }
    }

    /// Words in their box as their camera has them, turned by this much: they turn round the middle of
    /// what is written, not of the box it is in. (`one_row`: whose lines run past the box and aren't
    /// broken.) `None` where that middle isn't known.
    fn turned_about_the_words(&self, text: &Object, by: f32, one_row: bool) -> Option<Object> {
        let mut turned = text.clone();
        let ObjectKind::Text { style, .. } = &mut turned.kind else { return None };
        // (Drawn, a margin below nothing is none.)
        let margins = style.margins.unwrap_or_default().map(|margin| margin.max(0.0));
        let (align, valign, [left, above, right, below]) = (style.align, style.valign, margins);
        style.margins = Some(margins);
        let line = self.reader.longest_line(&turned)?;
        let mut wide = turned.clone();
        let frame = wide.frame.as_mut()?;
        if one_row {
            frame.w = frame.w.max(line * 1.03 + left + right);
        }
        let high = self.reader.height_of(&wide)?;
        let frame = turned.frame.as_mut()?;
        // (Words that don't fit are drawn smaller.)
        let room = (frame.w - left - right, frame.h - high);
        if !one_row && (room.0 <= 0.0 || room.1 < 0.0) {
            return None;
        }
        // How far the words' middle is from the box's.
        let line = if one_row { line } else { line.min(room.0) };
        let across = match align {
            Some(Align::Center) => 0.0,
            Some(Align::Right) => (room.0 - line) / 2.0,
            _ => (line - room.0) / 2.0,
        } + (left - right) / 2.0;
        let down = match valign {
            Some(VAlign::Top) => -room.1 / 2.0,
            Some(VAlign::Bottom) => room.1 / 2.0,
            _ => 0.0,
        } + (above - below) / 2.0;
        let at = |turn: f32| {
            let (sin, cos) = turn.to_radians().sin_cos();
            (across * cos - down * sin, across * sin + down * cos)
        };
        let (before, now) = (at(text.rotation), at(text.rotation + by));
        if !one_row {
            (frame.x, frame.y) = (frame.x + before.0 - now.0, frame.y + before.1 - now.1);
            return Some(turned);
        }
        // (A box round the words alone: one with its margins could reach far past the slide.)
        let middle = (frame.x + frame.w / 2.0 + before.0, frame.y + frame.h / 2.0 + before.1);
        let (w, h) = (line * 1.03 + 1.0, high - above - below + 1.0);
        *frame = SlideRect { x: middle.0 - w / 2.0, y: middle.1 - h / 2.0, w, h };
        if let ObjectKind::Text { style, .. } = &mut turned.kind {
            style.margins = Some([0.0; 4]);
        }
        Some(turned)
    }

    /// A shape's words as a text object, or `None` when it has none.
    fn text<'x, 'y: 'x>(
        &mut self,
        chain: &[Node<'x, 'y>],
        key: Option<&PlaceholderKey>,
        parts: &Parts,
        frame: SlideRect,
    ) -> Option<Words> {
        // (A chart's words are in one of another name.)
        let words_of = |shape: Node<'x, 'y>| child(shape, "txBody").or_else(|| child(shape, "rich"));
        let body = words_of(chain[0])?;
        // The weakest style first: the deck's, the master's for this kind of text, then the
        // master's, layout's and shape's own list styles.
        let counts = self.reader.counts;
        let styles = [parts.default_style, parts.master_styles.filter(|_| key.is_some())];
        counts.add(|now| &mut now.again, styles.iter().flatten().map(|node| node.descendants().len()).sum());
        let mut containers: Vec<Node> = Vec::new();
        containers.extend(parts.default_style);
        if let Some(key) = key
            && let Some(styles) = parts.master_styles
        {
            let name = match style_of(key) {
                Style::Title => "titleStyle",
                Style::Body => "bodyStyle",
                Style::Other => "otherStyle",
            };
            containers.extend(child(styles, name));
        }
        for node in chain.iter().rev() {
            if let Some(list) = words_of(*node).and_then(|b| child(b, "lstStyle")) {
                containers.push(list);
            }
        }
        let theme = self.theme;
        let colours = Colours { theme, map: &self.map, placeholder: None };
        // What the shape's own style names goes over all but the shape's own list.
        let own_list = words_of(chain[0]).is_some_and(|b| child(b, "lstStyle").is_some());
        let named_at = containers.len() - usize::from(own_list);
        let reference = child(chain[0], "style").and_then(|s| child(s, "fontRef"));
        let font_ref = reference.and_then(|r| colours.inside(r));
        // Which of the theme's two typefaces.
        let face_ref = match reference.and_then(|r| r.attribute("idx")) {
            Some("major") => Some(&theme.major),
            Some("minor") => Some(&theme.minor),
            _ => None,
        }
        .filter(|face| !face.is_empty());

        let mut lines: Vec<String> = Vec::new();
        let mut levels: [Option<Level>; 9] = Default::default();
        // Each look, with how many letters have it, and where each is in that list.
        let mut kinds: Vec<(Level, usize)> = Vec::new();
        let mut kind_at: HashMap<LookKey, usize> = HashMap::new();
        let mut first: Option<Level> = None;
        // Each run with letters in it: where it starts in the words (counting characters, line
        // breaks included), how long it is, and its look.
        let mut runs: Vec<(usize, usize, Level)> = Vec::new();
        // The paragraphs without words, with the line break after each, and how high they are.
        let mut empties: Vec<(std::ops::Range<usize>, f64)> = Vec::new();
        let mut pos = 0usize;
        // Each paragraph as the file lays it out, and which one each line is of.
        let mut laid: Vec<Laid> = Vec::new();
        let mut line_of: Vec<usize> = Vec::new();
        let mut equations = false;
        let mut signs_lost = false;
        for paragraph in children(body, "p") {
            let properties = child(paragraph, "pPr");
            let at = properties.and_then(|p| num(p, "lvl")).unwrap_or(0.0).clamp(0.0, 8.0) as usize;
            let found = levels[at].get_or_insert_with(|| {
                let (others, own) = containers.split_at(named_at);
                let start = self.words_from.clone().unwrap_or_default();
                let mut level = level_from(start, others, at, &colours, theme);
                if font_ref.is_some() {
                    (level.colour, level.gradient) = (font_ref, None);
                }
                if let Some(face) = face_ref {
                    level.font = Some(face.clone());
                }
                level_from(level, own, at, &colours, theme)
            });
            let mut level = found.clone();
            if let Some(table) = &self.cell_look {
                level.follow(table);
            }
            if let Some(properties) = properties {
                level.overlay_paragraph(properties, &colours, theme);
            }
            let mut line = String::new();
            let mut lined: Vec<String> = Vec::new();
            let start = pos;
            for element in paragraph_parts(paragraph) {
                match element.tag_name().name() {
                    "r" | "fld" | "m" => {
                        if !counts.add(|now| &mut now.runs, 1) {
                            return None;
                        }
                        if is(element, "fld") && field_left_out(element) {
                            continue;
                        }
                        let equation = is(element, "m");
                        equations |= equation;
                        // (A tab has no letter in a typeface: it would show as an empty box.)
                        let text: String = element
                            .descendants()
                            .filter(|n| is(*n, "t") && (equation || n.parent() == Some(element)))
                            .filter_map(|t| t.text())
                            .collect::<String>()
                            .replace('\t', "    ")
                            // (Some characters break a line too, and only one of them does so here.)
                            .replace("\r\n", "\n")
                            .replace(['\r', '\u{85}', '\u{2028}', '\u{2029}'], "\n");
                        let mut run = level.clone();
                        if let Some(rpr) = child(element, "rPr") {
                            run.overlay_run(rpr, &colours, theme);
                        }
                        let letters = text.chars().filter(|c| !c.is_whitespace()).count();
                        let long = text.chars().count();
                        if letters > 0 {
                            runs.push((pos, long, run.clone()));
                            let at = *kind_at.entry(run.look_key()).or_insert(kinds.len());
                            match kinds.get_mut(at) {
                                Some((_, n)) => *n += letters,
                                None => kinds.push((run, letters)),
                            }
                        }
                        line.push_str(&text);
                        pos += long;
                    }
                    "br" => {
                        lined.push(std::mem::take(&mut line));
                        pos += 1;
                    }
                    _ => {}
                }
            }
            lined.push(line);
            pos += 1;
            let worded = lined.iter().any(|l| !l.trim().is_empty());
            let begins_empty = lined[0].split('\n').next().is_none_or(|row| row.trim().is_empty());
            // (A dot goes by the first of the words after it.)
            let ahead = runs.partition_point(|(from, ..)| *from < start);
            let ahead = runs.get(ahead).map_or((level.colour, level.size), |(.., run)| (run.colour, run.size));
            let ahead = (ahead.0.unwrap_or(Rgba::BLACK), ahead.1.unwrap_or(18.0));
            let (size, least) = if worded {
                first.get_or_insert_with(|| level.clone());
                // The paragraph's rows are as high as its largest letters.
                let own = runs.iter().rev().take_while(|(from, ..)| *from >= start);
                own.map(|(.., run)| run.size.unwrap_or(18.0))
                    .fold((0.0, f64::MAX), |(most, least), size| (size.max(most), size.min(least)))
            } else {
                let mut empty = level.clone();
                if let Some(end) = child(paragraph, "endParaRPr") {
                    empty.overlay_run(end, &colours, theme);
                }
                let size = empty.size.unwrap_or(18.0);
                empties.push((start..pos, size));
                (size, size)
            };
            // (A run may have a line break in it.)
            let nth = line_of.last().map_or(0, |last| last + 1);
            line_of.extend(lined.iter().flat_map(|line| line.split('\n')).map(|_| nth));
            // (Past so many, lines have no looks of their own.)
            if laid.len() < MOST_PARAGRAPHS {
                level.sign_picture = self.sign_picture(&level, parts);
                let has_one = level.sign_blip.is_some() && level.bullet == Some(Bullet::Dots);
                signs_lost |= worded && has_one && level.sign_picture.is_none();
                level.unlinked = runs.iter().find(|(from, ..)| *from >= start).and_then(|(.., run)| run.unlinked);
                laid.push(Laid { level, depth: at, size, least, ahead, worded, begins_empty });
            }
            lines.extend(lined);
        }
        let first = first?;
        // The box: insets, anchor and fitting, from the shape or what it inherits.
        let mut inset = [91_440.0, 45_720.0, 91_440.0, 45_720.0];
        let (mut anchor, mut fit, mut scale, mut wrap) = (None, None::<&str>, 1.0, None);
        let mut columns = (1.0, 0.0);
        for node in chain.iter().rev() {
            let Some(properties) = words_of(*node).and_then(|b| child(b, "bodyPr")) else { continue };
            for (at, name) in ["lIns", "tIns", "rIns", "bIns"].iter().enumerate() {
                if let Some(v) = num(properties, name) {
                    inset[at] = v;
                }
            }
            anchor = properties.attribute("anchor").or(anchor);
            wrap = properties.attribute("wrap").or(wrap);
            columns = (num(properties, "numCol").unwrap_or(columns.0), num(properties, "spcCol").unwrap_or(columns.1));
            let fitting = properties
                .children()
                .filter(Node::is_element)
                .find(|c| matches!(c.tag_name().name(), "normAutofit" | "noAutofit" | "spAutoFit"));
            if let Some(f) = fitting {
                fit = Some(f.tag_name().name());
                scale = num(f, "fontScale").map_or(1.0, |s| s / 100_000.0);
            }
        }

        // (A cell of a table has its own.)
        let anchor = child(chain[0], "tcPr").and_then(|cell| cell.attribute("anchor")).or(anchor);
        // Empty lines above the words move them down, and those below move them up where the words
        // stand in the middle or at the bottom. Elsewhere those say nothing.
        while !matches!(anchor, Some("ctr" | "b")) && lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        let words = lines.join("\n");
        line_of.truncate(words.matches('\n').count() + 1);
        if !counts.add(|now| &mut now.text, words.len()) {
            return None;
        }
        let dominant = kinds.iter().max_by_key(|(_, n)| *n).map(|(k, _)| k.clone()).unwrap_or_else(|| first.clone());

        let size = dominant.size.unwrap_or(18.0) * scale;
        let line_height = match first.line {
            Some((true, share)) => (share * SINGLE) as f32,
            Some((false, points)) => (points / size.max(1.0)) as f32,
            None => SINGLE as f32,
        };
        let font = dominant
            .font
            .clone()
            .filter(|f| !f.is_empty())
            .or_else(|| Some(theme.minor.clone()).filter(|f| !f.is_empty()));
        let g = self.geometry;
        let align = first.align.unwrap_or(Align::Left);
        let (list, paragraph_spacing, mut paragraphs) =
            looks_of_lines(&laid, &line_of, (align, line_height, size), scale, g);
        signs_lost |= !self.count_sign_pictures(&mut paragraphs);
        let all_caps = runs.iter().all(|(_, _, run)| run.caps.flatten() == Some(sp_model::Capitals::All));
        let style = TextStyle {
            font_family: font,
            size: Some(g.points(size).max(1.0)),
            weight: Some(if dominant.bold == Some(true) { 700 } else { 400 }),
            italic: Some(dominant.italic == Some(true)),
            fill: Some(dominant.colour.unwrap_or(Rgba::BLACK)),
            align: Some(align),
            // (Half of it lies over the letter there. Ours lies wholly outside.)
            outline_width: Some(
                dominant.outline.flatten().map_or(0.0, |(width, _)| (g.units(width) / 2.0).min(WIDEST_OUTLINE)),
            ),
            outline_color: dominant.outline.flatten().map(|(_, colour)| colour),
            shadow: Some(dominant.shadow.flatten().is_some()),
            shadow_look: dominant.shadow.flatten().map(|cast| g.shadow(cast)),
            gradient: dominant.gradient.clone(),
            valign: Some(match anchor {
                Some("ctr") => VAlign::Middle,
                Some("b") => VAlign::Bottom,
                _ => VAlign::Top,
            }),
            caps: Some(if all_caps { Caps::AllCaps } else { Caps::None }),
            underline: Some(dominant.underline == Some(true)),
            strike: Some(dominant.strike == Some(true)),
            scaling: Some(if fit == Some("normAutofit") { Scaling::TextDown } else { Scaling::None }),
            line_height: Some(line_height),
            letter_spacing: Some(
                g.points(dominant.apart.unwrap_or(0.0) * scale).clamp(*ROOM_BETWEEN.start(), *ROOM_BETWEEN.end()),
            ),
            margins: Some([g.units(inset[0]), g.units(inset[1]), g.units(inset[2]), g.units(inset[3])]),
            list: Some(list),
            paragraph_spacing: Some(paragraph_spacing),
            baseline: Some(0.0),
            // (As far apart as a file says, but for what a slide has no room for.)
            columns: sp_model::Columns::new(columns.0 as u8, g.units(columns.1).max(0.0))
                .filter(|_| wrap != Some("none")),
            ..TextStyle::default()
        };
        // Words whose run looks different from the box's keep their own look.
        let box_size = g.points(size).max(1.0);
        let face = |k: &Level| {
            k.font.clone().filter(|f| !f.is_empty()).or_else(|| Some(theme.minor.clone()).filter(|f| !f.is_empty()))
        };
        let spans: Vec<sp_model::TextSpan> = runs
            .iter()
            .map(|(from, long, run)| {
                let run_size = g.points(run.size.unwrap_or(18.0) * scale).max(1.0);
                let own = sp_model::SpanStyle {
                    font_family: Some(face(run)).filter(|f| *f != face(&dominant)).flatten(),
                    size: ((run_size - box_size).abs() > 0.5).then_some(run_size),
                    weight: ((run.bold == Some(true)) != (dominant.bold == Some(true)))
                        .then_some(if run.bold == Some(true) { 700 } else { 400 }),
                    italic: ((run.italic == Some(true)) != (dominant.italic == Some(true)))
                        .then_some(run.italic == Some(true)),
                    underline: ((run.underline == Some(true)) != (dominant.underline == Some(true)))
                        .then_some(run.underline == Some(true)),
                    strike: ((run.strike == Some(true)) != (dominant.strike == Some(true)))
                        .then_some(run.strike == Some(true)),
                    fill: (run.colour.unwrap_or(Rgba::BLACK) != dominant.colour.unwrap_or(Rgba::BLACK)
                        || (run.gradient != dominant.gradient))
                        .then(|| run.colour.unwrap_or(Rgba::BLACK)),
                    ..run.word_looks(all_caps)
                };
                sp_model::TextSpan::new(*from, from + long, own)
            })
            .chain(empties.into_iter().filter_map(|(at, size)| {
                let size = g.points(size * scale).max(1.0);
                let own = sp_model::SpanStyle { size: Some(size), ..Default::default() };
                ((size - box_size).abs() > 0.5).then(|| sp_model::TextSpan::new(at.start, at.end, own))
            }))
            .collect();
        let spans = sp_model::TextSpan::normalize(spans, words.chars().count());
        let mut object = base_object("Text", frame);
        object.kind = ObjectKind::Text { text: words, style, spans, paragraphs };
        if signs_lost {
            self.flag(t("notices.pptx.picture_unread", "a picture couldn't be read"));
        }
        if equations {
            self.flag(t("notices.pptx.equation_plain", "an equation came in as plain letters"));
        }
        Some(Words {
            object,
            still: dominant.shadow.flatten().is_some_and(|cast| cast.still),
            unbroken: wrap == Some("none"),
            line_of,
        })
    }
}

/// What tells one run's look from another's: size, bold, italic, underline, strike, colour,
/// typeface, capitals, and what few have.
type LookKey = (Option<u64>, [Option<bool>; 4], Option<[u8; 4]>, Option<String>, Option<bool>, Option<String>);

impl Level {
    fn look_key(&self) -> LookKey {
        (
            // (Adding nothing makes a zero with a minus the plain one, which is as large.)
            self.size.map(|size| (size + 0.0).to_bits()),
            [self.bold, self.italic, self.underline, self.strike],
            self.colour.map(|c| [c.r, c.g, c.b, c.a]),
            self.font.clone(),
            self.caps.map(|caps| caps.is_some()),
            {
                let rare = (self.apart.filter(|room| *room != 0.0), self.outline.flatten(), self.shadow.flatten());
                (rare != (None, None, None) || self.gradient.is_some()).then(|| format!("{rare:?} {:?}", self.gradient))
            },
        )
    }
}

/// The notes on a slide's notes page: the words of its body placeholder.
fn notes_of(reader: &Reader, rels: &Rels) -> Option<String> {
    let path = related(rels, "notesSlide")?;
    let document = reader.doc(&path)?;
    let tree = tree_of(&document)?;
    let body =
        tree.children().filter(|s| is(*s, "sp")).find(|s| placeholder_of(*s).is_some_and(|k| k.kind == "body"))?;
    let lines: Vec<String> = children(child(body, "txBody")?, "p").map(paragraph_words).collect();
    let text = lines.join("\n");
    let text = text.trim();
    reader.counts.add(|now| &mut now.text, text.len());
    (!text.is_empty()).then(|| text.to_owned())
}

/// The colour mapping a master says (`clrMap`) or a layout or slide overrides.
fn colour_map(document: &Document, over: bool) -> Option<HashMap<String, String>> {
    let name = if over { "overrideClrMapping" } else { "clrMap" };
    let element = document.descendants().find(|n| is(*n, name))?;
    Some(element.attributes().map(|a| (a.name().to_owned(), a.value().to_owned())).collect())
}

/// Reads a `.pptx` into slides. `save` keeps a picture and says the name it was kept under
/// and the bytes of its file; `most` is the most slides read. Once `stop` is true the reading ends, between
/// slides or within one, and nothing comes in; so does that of a deck with more in it than any.
/// `videos` keeps those in the file.
pub fn read_with_videos(
    bytes: &[u8],
    name: &str,
    most: usize,
    save: &mut Save<'_>,
    videos: &Videos,
    stop: &dyn Fn() -> bool,
) -> Result<Read, String> {
    read_within(bytes, name, most, save, Some(videos), &Counts::new(MOST, stop))
}

/// [`read_with_videos`] without the videos.
#[cfg(test)]
pub(crate) fn read(
    bytes: &[u8],
    name: &str,
    most: usize,
    save: &mut Save<'_>,
    stop: &dyn Fn() -> bool,
) -> Result<Read, String> {
    read_within(bytes, name, most, save, None, &Counts::new(MOST, stop))
}

fn read_within(
    bytes: &[u8],
    name: &str,
    most: usize,
    save: &mut Save<'_>,
    videos: Option<&Videos>,
    counts: &Counts,
) -> Result<Read, String> {
    let package = open_package(bytes, name, counts.stop)?;
    let mut reader = Reader::new(&package, counts);
    reader.videos = videos;
    reader.zip = bytes;
    let read = read_slides(&reader, most, save);
    match counts.halted.get() {
        Some(Halt::Stopped) => Err(stopped(name)),
        Some(Halt::TooMuch) => Err(refusal(name, ZipRefusal::UnpacksTooMuch)),
        None => read.ok_or_else(|| {
            tf("notices.pptx.unreadable", "{name} isn't a .pptx SoftPresenter can read.", &[("name", name)])
        }),
    }
}

/// The slides, as far as the reading goes on; `None` when the file's list of them can't be read.
fn read_slides(reader: &Reader, most: usize, save: &mut Save<'_>) -> Option<Read> {
    let presentation = reader.doc("ppt/presentation.xml")?;
    let presentation_rels = reader.rels("ppt/presentation.xml");
    let size = presentation.descendants().find(|n| is(*n, "sldSz"));
    let (cx, cy) = size
        .and_then(|s| Some((num(s, "cx")?, num(s, "cy")?)))
        .filter(|(w, h)| *w >= 1.0 && *h >= 1.0)
        .unwrap_or((9_144_000.0, 6_858_000.0));
    let geometry = Geometry::new(cx, cy);
    let default_style = presentation.descendants().find(|n| is(*n, "defaultTextStyle"));
    let mut result = Read::default();
    let list = presentation.descendants().find(|n| is(*n, "sldIdLst"));
    let mut slide_paths: Vec<&str> = list
        .map(|l| {
            children(l, "sldId")
                .filter_map(|s| presentation_rels.get(r_attr(s, "id")?).map(|(_, p)| p.as_str()))
                .collect()
        })
        .unwrap_or_default();
    result.all = slide_paths.len();
    slide_paths.truncate(most);
    let mut themes: HashMap<String, Rc<Theme>> = HashMap::new();
    for (at, path) in slide_paths.into_iter().enumerate() {
        if !reader.counts.goes_on() {
            break;
        }
        let number = at + 1;
        let slide_rels = reader.rels(path);
        let layout = related(&slide_rels, "slideLayout").map(|p| reader.base(&p, false));
        let layout = layout.as_deref();
        let master = layout.and_then(|l| related(&l.rels, "slideMaster")).map(|p| reader.base(&p, true));
        let master = master.as_deref();
        let theme_path = master.and_then(|m| related(&m.rels, "theme")).unwrap_or_default();
        let theme = themes
            .entry(theme_path.clone())
            .or_insert_with(|| {
                let mut theme = reader.theme(&theme_path).map(|d| read_theme(&d)).unwrap_or_default();
                theme.path = theme_path.clone();
                Rc::new(theme)
            })
            .clone();

        let Some(slide_doc) = reader.doc(path) else {
            result.slides.push(Slide::new(Vec::new()));
            result.check.push((number, vec![t("notices.pptx.slide_unread", "the slide couldn't be read").to_owned()]));
            continue;
        };
        let mut map = master.and_then(|m| m.map.clone()).unwrap_or_default();
        for over in [layout.and_then(|l| l.map.clone()), colour_map(&slide_doc, true)].into_iter().flatten() {
            map.extend(over);
        }
        let mut cx = SlideCx {
            reader,
            geometry,
            save: &mut *save,
            theme: &theme,
            map,
            objects: Vec::new(),
            flags: Vec::new(),
            in_diagram: false,
            diagram_turned: false,
            diagram_words: HashMap::new(),
            in_chart: false,
            words_from: None,
            own_plots: Vec::new(),
            group_fill: None,
            behind: None,
            behind_from: None,
            as_behind: HashSet::new(),
            unbroken: HashMap::new(),
            steps: Cell::new(0),
            sign_letters: Cell::new(0),
            leaning: HashMap::new(),
            still: HashSet::new(),
            see_through: HashMap::new(),
            cell_look: None,
            table_looks: tables::Looks::new(),
            letters: Letters::default(),
            video_clicks: HashMap::new(),
            clicks: clicks::clicks(&slide_doc),
            made: Vec::new(),
            paragraphs: HashMap::new(),
        };

        let mut backgrounds = vec![(slide_doc.descendants().find(|n| is(*n, "bg")), &slide_rels)];
        for base in [layout, master].into_iter().flatten() {
            backgrounds.push((base.node(base.background), &base.rels));
        }
        cx.add_background(&backgrounds);
        let backgrounds = cx.objects.len();

        let master_styles = master.and_then(|m| m.node(m.styles));
        let slide_shows = shows_master(&slide_doc);
        let layout_shows = layout.is_none_or(|l| l.shows_master);
        // Pictures and shapes of the master and layout sit behind the slide's own.
        for (base, shown) in [(master, slide_shows && layout_shows), (layout, slide_shows)] {
            let Some(base) = base.filter(|_| shown) else { continue };
            let parts = Parts { rels: &base.rels, default_style, master_styles, layout: None, master: None };
            for shape in base.shapes.iter().filter_map(|id| base.node(Some(*id))) {
                if !reader.counts.add(|now| &mut now.again, shape.descendants().len()) {
                    break;
                }
                cx.one_shape(shape, &parts, IDENTITY, false, 0);
                count_words(shape, 1, &mut cx.letters);
            }
        }
        let parts = Parts { rels: &slide_rels, default_style, master_styles, layout, master };
        if let Some(tree) = tree_of(&slide_doc) {
            for shape in tree.children().filter(Node::is_element) {
                if !reader.counts.goes_on() {
                    break;
                }
                let from = cx.objects.len();
                cx.one_shape(shape, &parts, IDENTITY, true, 0);
                if let Some(id) = clicks::id_of(shape).filter(|_| cx.clicks.is_some()) {
                    cx.made.push((id, from..cx.objects.len()));
                }
            }
            count_words(tree, 1, &mut cx.letters);
        }
        cx.keep_shadows_still();
        cx.take_parts_of_background();
        for (at, wide) in std::mem::take(&mut cx.unbroken) {
            if let Some(object) = cx.objects.get_mut(at) {
                widen(object, wide);
            }
        }
        cx.mark_what_lies_on_plots();
        for object in &cx.objects {
            if let ObjectKind::Text { text, .. } = &object.kind {
                count_letters(text, -1, &mut cx.letters);
            }
        }
        if cx.letters.values().any(|missing| *missing > 0) {
            cx.flag(t("notices.pptx.words_missing", "some words couldn't come in"));
        }
        cx.follow_clicks();
        if clicks::goes_on_by_time(&slide_doc) {
            cx.flag(t("notices.pptx.goes_on", "goes on by itself after a time in the file; here it waits for Next"));
        }
        cx.cut_at_the_edge(backgrounds);
        let flags = std::mem::take(&mut cx.flags);
        let mut slide = Slide::new(std::mem::take(&mut cx.objects));
        slide.enabled = flag(slide_doc.root_element(), "show") != Some(false);
        slide.notes = notes_of(reader, &slide_rels);
        result.slides.push(slide);
        if !flags.is_empty() {
            result.check.push((number, flags));
        }
    }
    Some(result)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use sp_model::ListStyle;

    use super::*;

    mod charts;
    mod everything;
    mod forms;
    mod lines;
    mod metafiles;
    mod objects;
    mod own_style;
    mod signs;
    mod svg;
    mod theme_looks;

    pub(super) const NS: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
        xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
        xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" \
        xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"";
    pub(super) const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

    pub(super) type TestSlide<'a> = (String, String, Vec<(&'a str, &'a str, &'a str)>);

    pub(super) fn zipped(parts: &[(String, Vec<u8>)]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in parts {
            writer.start_file(name.as_str(), options).unwrap();
            writer.write_all(bytes).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    pub(super) fn part(name: &str, body: &str) -> (String, Vec<u8>) {
        (name.to_owned(), format!("<?xml version=\"1.0\"?>{body}").into_bytes())
    }

    pub(super) fn rels(of: &str, links: &[(&str, &str, &str)]) -> (String, Vec<u8>) {
        let folder = folder_of(of);
        let file = of.rsplit('/').next().unwrap();
        let list: String = links
            .iter()
            .map(|(id, kind, target)| format!("<Relationship Id=\"{id}\" Type=\"{REL}/{kind}\" Target=\"{target}\"/>"))
            .collect();
        part(&format!("{folder}/_rels/{file}.rels"), &format!("<Relationships>{list}</Relationships>"))
    }

    pub(super) fn picture_bytes() -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, 2, 2);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&[200; 12]).unwrap();
        out
    }

    pub(super) fn text_shape(tag: &str, ph: &str, xfrm: &str, body: &str) -> String {
        format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"{tag}\"/><p:cNvSpPr/><p:nvPr>{ph}</p:nvPr></p:nvSpPr>\
             <p:spPr>{xfrm}</p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>{body}</p:txBody></p:sp>"
        )
    }

    pub(super) fn xfrm(x: i64, y: i64, w: i64, h: i64) -> String {
        format!("<a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm>")
    }

    pub(super) fn slide(extra_attrs: &str, background: &str, shapes: &str) -> String {
        format!(
            "<p:sld {NS} {extra_attrs}><p:cSld>{background}<p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/>\
             <p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"
        )
    }

    /// The parts every deck here has: a master with a title and a body (a bullet list), a layout
    /// that moves the title, and a theme.
    pub(super) fn frame(slides: &[TestSlide], extra: Vec<(String, Vec<u8>)>) -> Vec<u8> {
        frame_so_high(5_143_500, slides, extra)
    }

    pub(super) fn frame_so_high(cy: usize, slides: &[TestSlide], extra: Vec<(String, Vec<u8>)>) -> Vec<u8> {
        let ids: String =
            (0..slides.len()).map(|n| format!("<p:sldId id=\"{}\" r:id=\"rId{}\"/>", 256 + n, n + 2)).collect();
        let mut parts = vec![
            part(
                "ppt/presentation.xml",
                &format!(
                    "<p:presentation {NS}><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx=\"9144000\" cy=\"{cy}\"/>\
                     <p:defaultTextStyle><a:lvl1pPr><a:defRPr sz=\"1800\"/></a:lvl1pPr></p:defaultTextStyle></p:presentation>"
                ),
            ),
            part(
                "ppt/slideMasters/slideMaster1.xml",
                &format!(
                    "<p:sldMaster {NS}><p:cSld><p:bg><p:bgRef idx=\"1001\"><a:schemeClr val=\"bg1\"/></p:bgRef></p:bg>\
                     <p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}{}</p:spTree></p:cSld>\
                     <p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\"/>\
                     <p:txStyles><p:titleStyle><a:lvl1pPr algn=\"ctr\"><a:defRPr sz=\"4400\" b=\"1\"><a:solidFill><a:schemeClr val=\"tx2\"/></a:solidFill>\
                     <a:latin typeface=\"+mj-lt\"/></a:defRPr></a:lvl1pPr></p:titleStyle>\
                     <p:bodyStyle><a:lvl1pPr marL=\"342900\" algn=\"l\"><a:buChar char=\"&#8226;\"/><a:defRPr sz=\"2800\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill>\
                     <a:latin typeface=\"+mn-lt\"/></a:defRPr></a:lvl1pPr></p:bodyStyle><p:otherStyle/></p:txStyles></p:sldMaster>",
                    text_shape(
                        "Title",
                        "<p:ph type=\"title\"/>",
                        &xfrm(457200, 205979, 8229600, 857250),
                        "<a:p><a:endParaRPr/></a:p>"
                    )
                    .replace("<a:bodyPr/>", "<a:bodyPr anchor=\"ctr\"><a:normAutofit/></a:bodyPr>"),
                    text_shape(
                        "Body",
                        "<p:ph type=\"body\" idx=\"1\"/>",
                        &xfrm(457200, 1200150, 8229600, 3394472),
                        "<a:p><a:endParaRPr/></a:p>"
                    ),
                ),
            ),
            rels("ppt/slideMasters/slideMaster1.xml", &[("rId1", "theme", "../theme/theme1.xml")]),
            part(
                "ppt/slideLayouts/slideLayout1.xml",
                &format!(
                    "<p:sldLayout {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}{}</p:spTree></p:cSld></p:sldLayout>",
                    text_shape(
                        "Title",
                        "<p:ph type=\"title\"/>",
                        &xfrm(914400, 300000, 7315200, 700000),
                        "<a:p><a:endParaRPr/></a:p>"
                    ),
                    text_shape("Body", "<p:ph idx=\"1\"/>", "", "<a:p><a:endParaRPr/></a:p>"),
                ),
            ),
            rels("ppt/slideLayouts/slideLayout1.xml", &[("rId1", "slideMaster", "../slideMasters/slideMaster1.xml")]),
            part(
                "ppt/theme/theme1.xml",
                "<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:themeElements><a:clrScheme name=\"t\">\
                 <a:dk1><a:sysClr val=\"windowText\" lastClr=\"000000\"/></a:dk1><a:lt1><a:sysClr val=\"window\" lastClr=\"FFFFFF\"/></a:lt1>\
                 <a:dk2><a:srgbClr val=\"1F497D\"/></a:dk2><a:lt2><a:srgbClr val=\"EEECE1\"/></a:lt2>\
                 <a:accent1><a:srgbClr val=\"4F81BD\"/></a:accent1><a:hlink><a:srgbClr val=\"0000FF\"/></a:hlink></a:clrScheme>\
                 <a:fontScheme name=\"f\"><a:majorFont><a:latin typeface=\"Georgia\"/></a:majorFont><a:minorFont><a:latin typeface=\"Verdana\"/></a:minorFont></a:fontScheme>\
                 <a:fmtScheme name=\"x\"><a:bgFillStyleLst><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>",
            ),
        ];
        let mut links = vec![("rId1", "slideMaster", "slideMasters/slideMaster1.xml")];
        let paths: Vec<String> = (1..=slides.len()).map(|n| format!("slides/slide{n}.xml")).collect();
        let ids: Vec<String> = (0..slides.len()).map(|n| format!("rId{}", n + 2)).collect();
        for (n, path) in paths.iter().enumerate() {
            links.push((ids[n].as_str(), "slide", path.as_str()));
        }
        parts.push(rels("ppt/presentation.xml", &links));
        for (n, (_, xml, targets)) in slides.iter().enumerate() {
            let name = format!("ppt/slides/slide{}.xml", n + 1);
            parts.push((name.clone(), format!("<?xml version=\"1.0\"?>{xml}").into_bytes()));
            let mut all = vec![("rIdL", "slideLayout", "../slideLayouts/slideLayout1.xml")];
            all.extend(targets.iter().copied());
            parts.push(rels(&name, &all));
        }
        parts.extend(extra);
        zipped(&parts)
    }

    /// Nothing stops the reading.
    pub(super) fn on() -> bool {
        false
    }

    pub(super) fn numbered_saver() -> impl FnMut(&[u8], &str, Option<[f32; 4]>) -> Result<Kept, String> {
        let mut count = 0;
        move |_, ending, _| {
            count += 1;
            Ok((format!("picture-{count}.{ending}"), 2))
        }
    }

    pub(crate) fn sample() -> Vec<u8> {
        let chart_frame = "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"5\" name=\"Chart\"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>\
            <p:xfrm><a:off x=\"1000000\" y=\"1000000\"/><a:ext cx=\"4000000\" cy=\"2000000\"/></p:xfrm>\
            <a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart xmlns:c=\"c\" r:id=\"rId9\"/></a:graphicData></a:graphic></p:graphicFrame>";
        let fallback_picture = "<p:pic><p:nvPicPr><p:cNvPr id=\"6\" name=\"Chart picture\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>\
            <p:blipFill><a:blip r:embed=\"rId2\"/></p:blipFill><p:spPr><a:xfrm><a:off x=\"1000000\" y=\"1000000\"/><a:ext cx=\"4000000\" cy=\"2000000\"/></a:xfrm></p:spPr></p:pic>";
        let slides = vec![
            // 1: a title and a body, each taking its place and look from the layout and master.
            (
                String::new(),
                slide(
                    "",
                    "",
                    &format!(
                        "{}{}",
                        text_shape("Title 1", "<p:ph type=\"title\"/>", "", "<a:p><a:r><a:rPr lang=\"en-US\"/><a:t>Welcome</a:t></a:r></a:p>"),
                        text_shape(
                            "Content 2",
                            "<p:ph idx=\"1\"/>",
                            "",
                            "<a:p><a:r><a:t>First point</a:t></a:r></a:p><a:p><a:r><a:t>Second point</a:t></a:r></a:p>"
                        ),
                    ),
                ),
                vec![],
            ),
            // 2: a picture background, a text box, a rectangle.
            (
                String::new(),
                slide(
                    "",
                    "<p:bg><p:bgPr><a:blipFill><a:blip r:embed=\"rId2\"/></a:blipFill></p:bgPr></p:bg>",
                    &format!(
                        "{}<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"Box\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:prstGeom prst=\"rect\"/>\
                         <a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill><a:ln w=\"19050\"><a:solidFill><a:srgbClr val=\"00FF00\"/></a:solidFill></a:ln></p:spPr></p:sp>",
                        text_shape(
                            "TextBox 3",
                            "",
                            &xfrm(500000, 500000, 3000000, 800000),
                            "<a:p><a:pPr algn=\"r\"><a:lnSpc><a:spcPct val=\"150000\"/></a:lnSpc></a:pPr><a:r><a:rPr sz=\"2000\" b=\"1\" i=\"1\" u=\"sng\"><a:solidFill><a:srgbClr val=\"FF8800\"/></a:solidFill><a:latin typeface=\"Tahoma\"/></a:rPr><a:t>Hello</a:t></a:r>\
                             <a:r><a:rPr sz=\"3600\"/><a:t> yo</a:t></a:r></a:p>"
                        )
                        .replace("<p:cNvSpPr/>", "<p:cNvSpPr txBox=\"1\"/>"),
                        xfrm(1000000, 3000000, 2000000, 1000000),
                    ),
                ),
                vec![("rId2", "image", "../media/image1.png")],
            ),
            // 3: a chart with the picture the file keeps for it.
            (
                String::new(),
                slide(
                    "",
                    "",
                    &format!("<mc:AlternateContent><mc:Choice Requires=\"c14\">{chart_frame}</mc:Choice><mc:Fallback>{fallback_picture}</mc:Fallback></mc:AlternateContent>"),
                ),
                vec![("rId2", "image", "../media/image1.png")],
            ),
            // 4: hidden, with a chart that keeps no picture.
            (String::new(), slide("show=\"0\"", "", chart_frame), vec![]),
            // 5: with notes.
            (String::new(), slide("", "", ""), vec![("rIdN", "notesSlide", "../notesSlides/notesSlide1.xml")]),
        ];
        let notes = part(
            "ppt/notesSlides/notesSlide1.xml",
            &format!(
                "<p:notes {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}{}</p:spTree></p:cSld></p:notes>",
                text_shape("Slide image", "<p:ph type=\"sldImg\"/>", "", ""),
                text_shape(
                    "Notes",
                    "<p:ph type=\"body\" idx=\"1\"/>",
                    "",
                    "<a:p><a:r><a:t>Remember to pray.</a:t></a:r></a:p><a:p><a:r><a:t>Then the offering.</a:t></a:r></a:p>"
                ),
            ),
        );
        frame(&slides, vec![notes, ("ppt/media/image1.png".to_owned(), picture_bytes())])
    }

    pub(super) fn text_of(object: &Object) -> (&str, &TextStyle) {
        match &object.kind {
            ObjectKind::Text { text, style, .. } => (text, style),
            other => panic!("not text: {other:?}"),
        }
    }

    #[test]
    fn a_placeholder_takes_its_place_and_look_from_the_layout_and_master_and_theme() {
        let read = read(&sample(), "Sample.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert_eq!(read.slides.len(), 5);
        let first = &read.slides[0];
        // A white background (theme colour through the master's background style), then the title,
        // then the body.
        assert_eq!(first.objects.len(), 3, "{:?}", first.objects);
        assert_eq!(first.objects[0].fill, Some(Rgba::WHITE));
        let (words, title) = text_of(&first.objects[1]);
        assert_eq!(words, "Welcome");
        // The slide is 9144000 EMU wide: 1920 / 9144000 units per EMU, and 12700 EMU a point.
        let unit = 1920.0 / 9144000.0;
        let frame = first.objects[1].frame.unwrap();
        // The layout's place for the title wins over the master's.
        assert!(
            (f64::from(frame.x) - 914400.0 * unit).abs() < 0.01 && (f64::from(frame.w) - 7315200.0 * unit).abs() < 0.01
        );
        assert!((f64::from(title.size.unwrap()) - 44.0 * 12700.0 * unit).abs() < 0.01);
        assert_eq!(title.weight, Some(700));
        assert_eq!(title.align, Some(Align::Center));
        assert_eq!(title.fill, Some(Rgba::rgb(0x1F, 0x49, 0x7D)), "tx2 is dk2 in the theme");
        assert_eq!(title.font_family.as_deref(), Some("Georgia"));
        assert_eq!(title.valign, Some(VAlign::Middle));
        assert_eq!(title.scaling, Some(Scaling::TextDown));
        // The body: the master's place, its bullets, size, and the theme's body font.
        let (words, body) = text_of(&first.objects[2]);
        assert_eq!(words, "First point\nSecond point");
        let frame = first.objects[2].frame.unwrap();
        assert!((f64::from(frame.y) - 1200150.0 * unit).abs() < 0.01);
        assert_eq!(body.list, Some(ListStyle::Bullets));
        assert!((f64::from(body.size.unwrap()) - 28.0 * 12700.0 * unit).abs() < 0.01);
        assert_eq!(body.font_family.as_deref(), Some("Verdana"));
        assert_eq!(body.align, Some(Align::Left));
        assert!(read.check.iter().all(|(n, _)| *n != 1), "a plain slide needs no checking");
    }

    #[test]
    fn a_picture_background_a_text_box_and_a_shape_come_in() {
        let read = read(&sample(), "Sample.pptx", 300, &mut numbered_saver(), &on).unwrap();
        let second = &read.slides[1];
        let kinds: Vec<&str> = second
            .objects
            .iter()
            .map(|o| match &o.kind {
                ObjectKind::Image { .. } => "image",
                ObjectKind::Shape { .. } => "shape",
                ObjectKind::Text { .. } => "text",
                _ => "other",
            })
            .collect();
        assert_eq!(kinds, ["image", "text", "shape"]);
        let ObjectKind::Image { file, fit, .. } = &second.objects[0].kind else { unreachable!() };
        assert_eq!((file.as_str(), *fit), ("picture-1.png", ImageFit::Stretch));
        assert_eq!(second.objects[0].frame, Some(SlideRect { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 }));
        let (words, style) = text_of(&second.objects[1]);
        assert_eq!(words, "Hello yo");
        assert_eq!((style.weight, style.italic, style.underline), (Some(700), Some(true), Some(true)));
        assert_eq!(style.fill, Some(Rgba::rgb(0xFF, 0x88, 0x00)));
        assert_eq!(style.font_family.as_deref(), Some("Tahoma"));
        assert_eq!(style.align, Some(Align::Right));
        assert_eq!(style.line_height, Some(1.8), "150% of single spacing");
        // "Hello" (7 letters at 20 pt) against " world" (2 at 36 pt): 20 pt has more letters.
        assert!((f64::from(style.size.unwrap()) - 20.0 * 12700.0 * 1920.0 / 9144000.0).abs() < 0.01);
        assert_eq!(style.valign, Some(VAlign::Top));
        let shape = &second.objects[2];
        assert_eq!(shape.fill, Some(Rgba::rgb(255, 0, 0)));
        assert_eq!(shape.stroke.map(|s| s.color), Some(Rgba::rgb(0, 255, 0)));
        assert!(matches!(shape.kind, ObjectKind::Shape { shape: Shape::Rectangle, .. }));
        // The two sizes in the box are no longer a reason to check: the 36 point word is a span.
        assert!(read.check.iter().all(|(n, _)| *n != 2), "{:?}", read.check);
        let ObjectKind::Text { spans, .. } = &second.objects[1].kind else { unreachable!() };
        let bigger = f64::from(spans[0].style.size.unwrap());
        assert!((bigger - 36.0 * 12700.0 * 1920.0 / 9144000.0).abs() < 0.01, "{spans:?}");
        assert_eq!(spans[0].start..spans[0].end, 5..8, "the run \" yo\" in \"Hello yo\"");
    }

    #[test]
    fn a_chart_is_drawn_from_its_fallback_picture_or_left_out_and_named() {
        let read = read(&sample(), "Sample.pptx", 300, &mut numbered_saver(), &on).unwrap();
        let third = &read.slides[2];
        assert_eq!(third.objects.len(), 2, "the white background and the chart's picture: {:?}", third.objects);
        assert!(matches!(third.objects[1].kind, ObjectKind::Image { .. }));
        let fourth = &read.slides[3];
        assert_eq!(fourth.objects.len(), 1, "only the background: the chart keeps no picture");
        let why: HashMap<usize, String> = read.check.iter().map(|(n, w)| (*n, w.join("; "))).collect();
        assert!(why[&3].contains("a chart came in as its picture"), "{why:?}");
        assert!(why[&4].contains("a chart couldn't come in"), "{why:?}");
        let note = crate::deck::came_in_note("Sample", read.slides.len(), None, &read.check);
        assert!(note.starts_with("\u{201c}Sample\u{201d} came in as 5 slides. Check slides 3 and 4: "), "{note}");
        assert!(note.contains("a chart came in as its picture; a chart couldn't come in"), "{note}");
    }

    const DRAWN_KIND: &str = "http://schemas.microsoft.com/office/2007/relationships/diagramDrawing";

    /// A slide's frame around diagram number `n`, 1,000,000 across and 500,000 down.
    fn diagram_frame(n: usize) -> String {
        format!(
            "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"6\" name=\"Plan {n}\"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>\
             <p:xfrm><a:off x=\"1000000\" y=\"500000\"/><a:ext cx=\"4000000\" cy=\"2000000\"/></p:xfrm>\
             <a:graphic><a:graphicData uri=\"d\"><dgm:relIds xmlns:dgm=\"d\" r:dm=\"rIdD{n}\" r:cs=\"rIdC{n}\"/></a:graphicData></a:graphic></p:graphicFrame>"
        )
    }

    /// One shape of a diagram's drawing: where it is, more of its properties, its words and their box.
    pub(super) fn drawn(xfrm: &str, properties: &str, words: &str, words_in: &str) -> String {
        let words = match words {
            "" => String::new(),
            words => format!(
                "<dsp:txBody><a:bodyPr anchor=\"ctr\"/><a:lstStyle/><a:p><a:pPr algn=\"ctr\"/><a:r><a:rPr sz=\"3100\"/><a:t>{words}</a:t></a:r></a:p></dsp:txBody>"
            ),
        };
        format!(
            "<dsp:sp><dsp:nvSpPr><dsp:cNvPr id=\"0\" name=\"\"/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr>{xfrm}{properties}</dsp:spPr>\
             <dsp:style><a:lnRef idx=\"0\"/><a:fillRef idx=\"0\"/><a:fontRef idx=\"minor\"><a:schemeClr val=\"lt1\"/></a:fontRef></dsp:style>{words}{words_in}</dsp:sp>"
        )
    }

    pub(super) fn drawing(n: usize, shapes: &str) -> (String, Vec<u8>) {
        part(
            &format!("ppt/diagrams/drawing{n}.xml"),
            &format!(
                "<dsp:drawing {NS} xmlns:dsp=\"dsp\"><dsp:spTree><dsp:nvGrpSpPr/><dsp:grpSpPr/>{shapes}</dsp:spTree></dsp:drawing>"
            ),
        )
    }

    /// A diagram's data: "First & last" with "Under it" below it, then "Second", listed in another
    /// order; `drawn` is the slide's link to its drawing.
    pub(super) fn diagram_data(n: usize, drawn: &str) -> (String, Vec<u8>) {
        let point = |id: &str, words: &str| {
            format!(
                "<dgm:pt modelId=\"{id}\"><dgm:t><a:bodyPr/><a:p><a:r><a:t>{words}</a:t></a:r></a:p></dgm:t></dgm:pt>"
            )
        };
        part(
            &format!("ppt/diagrams/data{n}.xml"),
            &format!(
                "<dgm:dataModel {NS} xmlns:dgm=\"d\"><dgm:ptLst><dgm:pt modelId=\"0\" type=\"doc\"/>{}{}{}<dgm:pt modelId=\"9\" type=\"pres\"/></dgm:ptLst>\
                 <dgm:cxnLst><dgm:cxn srcId=\"0\" destId=\"2\" srcOrd=\"1\"/><dgm:cxn srcId=\"0\" destId=\"1\" srcOrd=\"0\"/><dgm:cxn srcId=\"1\" destId=\"3\" srcOrd=\"0\"/>\
                 <dgm:cxn srcId=\"3\" destId=\"0\" srcOrd=\"0\"/><dgm:cxn type=\"presOf\" srcId=\"2\" destId=\"9\" srcOrd=\"0\"/></dgm:cxnLst>\
                 <dgm:extLst><a:ext uri=\"x\"><dsp:dataModelExt xmlns:dsp=\"dsp\" relId=\"{drawn}\"/></a:ext></dgm:extLst></dgm:dataModel>",
                point("3", "Under it"),
                point("2", "Second"),
                point("1", "First &amp; last"),
            ),
        )
    }

    /// A deck of one slide with diagrams, each linked to its data and to a drawing.
    pub(super) fn diagram_deck(diagrams: usize, parts: Vec<(String, Vec<u8>)>) -> Vec<u8> {
        let targets: Vec<[String; 6]> = (1..=diagrams)
            .map(|n| {
                [
                    format!("rIdD{n}"),
                    format!("../diagrams/data{n}.xml"),
                    format!("rIdS{n}"),
                    format!("../diagrams/drawing{n}.xml"),
                    format!("rIdC{n}"),
                    format!("../diagrams/colors{n}.xml"),
                ]
            })
            .collect();
        let links = targets
            .iter()
            .flat_map(|[d, data, s, drawing, c, colours]| {
                [
                    (d.as_str(), "diagramData", data.as_str()),
                    (s.as_str(), "diagramDrawing", drawing.as_str()),
                    (c.as_str(), "diagramColors", colours.as_str()),
                ]
            })
            .collect();
        let frames: String = (1..=diagrams).map(diagram_frame).collect();
        let deck = frame(&[(String::new(), slide("", "", &frames), links)], parts);
        // The drawing's link is of a kind of its own, not the standard's.
        let name = "ppt/slides/_rels/slide1.xml.rels";
        let links = unzip_all(&deck).into_iter().find(|(at, _)| at == name).unwrap().1;
        let links = String::from_utf8(links).unwrap().replace(&format!("{REL}/diagramDrawing"), DRAWN_KIND);
        with_part(&deck, name, &links)
    }

    pub(super) fn words_on(slide: &Slide) -> Vec<&str> {
        slide
            .objects
            .iter()
            .filter_map(|o| match &o.kind {
                ObjectKind::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    const ROUND: &str = "<a:prstGeom prst=\"roundRect\"/><a:solidFill><a:schemeClr val=\"accent1\"/></a:solidFill>";

    #[test]
    fn a_diagram_comes_in_as_the_shapes_and_words_it_was_drawn_with() {
        let words_in =
            "<dsp:txXfrm><a:off x=\"100000\" y=\"200000\"/><a:ext cx=\"1800000\" cy=\"600000\"/></dsp:txXfrm>";
        let shapes = drawn(&xfrm(0, 100000, 2000000, 800000), ROUND, "First &amp; last Under it", words_in)
            + &drawn(&xfrm(2000000, 100000, 2000000, 800000), "<a:prstGeom prst=\"rect\"/><a:noFill/>", "Second", "");
        let deck = diagram_deck(1, vec![diagram_data(1, "rIdS1"), drawing(1, &shapes)]);
        let read = read(&deck, "Plan.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert!(read.check.is_empty(), "all of it came in: {:?}", read.check);
        let objects = &read.slides[0].objects;
        assert_eq!(objects.len(), 4, "the background, a shape and two texts: {objects:?}");
        assert!(objects[1..].iter().all(|o| o.name == "Plan 1"), "named as the slide names the diagram");
        // Placed from the frame's corner (1,000,000 across, 500,000 down).
        let unit = 1920.0 / 9_144_000.0;
        let at =
            |o: &Object| o.frame.map(|f| [f.x, f.y, f.w, f.h].map(|v| (f64::from(v) / unit).round() as i64)).unwrap();
        assert_eq!(at(&objects[1]), [1000000, 600000, 2000000, 800000]);
        assert!(matches!(objects[1].kind, ObjectKind::Shape { shape: Shape::RoundedRect, .. }));
        assert_eq!(objects[1].fill, Some(Rgba::rgb(0x4F, 0x81, 0xBD)), "the theme's first accent colour");
        // Its words are in the box the drawing gives them, in the colour of its style.
        assert_eq!(at(&objects[2]), [1100000, 700000, 1800000, 600000]);
        let (words, style) = text_of(&objects[2]);
        assert_eq!((words, style.fill, style.align), ("First & last Under it", Some(Rgba::WHITE), Some(Align::Center)));
        assert!((f64::from(style.size.unwrap()) - 31.0 * 12700.0 * unit).abs() < 0.01);
        // Without a box of their own, in the shape's.
        assert_eq!(at(&objects[3]), [3000000, 600000, 2000000, 800000]);
        assert_eq!(text_of(&objects[3]).0, "Second");
    }

    #[test]
    fn two_diagrams_on_a_slide_each_take_their_own_drawing() {
        let shape = |words: &str| drawn(&xfrm(0, 0, 2000000, 800000), ROUND, words, "");
        // The first diagram's data names the second link, and the other way round.
        let parts = vec![
            diagram_data(1, "rIdS2"),
            diagram_data(2, "rIdS1"),
            drawing(1, &shape("Of the second")),
            drawing(2, &shape("Of the first")),
        ];
        let read = read(&diagram_deck(2, parts), "Two.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert_eq!(words_on(&read.slides[0]), ["Of the first", "Of the second"]);
    }

    #[test]
    fn a_diagram_with_no_drawing_comes_in_as_its_words_and_its_slide_is_named() {
        // No drawing, one that can't be read, one with no words in it, and a link to another part.
        let hostile = |n| part(&format!("ppt/diagrams/drawing{n}.xml"), "<!DOCTYPE x []><x/>");
        let empty = drawing(1, &drawn(&xfrm(0, 0, 2000000, 800000), ROUND, "", ""));
        for parts in [
            vec![diagram_data(1, "rIdS1")],
            vec![diagram_data(1, "rIdS1"), hostile(1)],
            vec![diagram_data(1, "rIdS1"), empty],
            vec![diagram_data(1, "rIdL")],
        ] {
            let read = read(&diagram_deck(1, parts), "Words.pptx", 300, &mut numbered_saver(), &on).unwrap();
            let words = ["First & last\nUnder it", "Second"];
            assert_eq!(words_on(&read.slides[0]), words, "in the diagram's order");
            assert_eq!(read.slides[0].objects.len(), 3, "the slide's background and a box for each main point");
            assert_eq!(read.check, [(1, vec!["a diagram's points came in as boxes, not in its own form".to_owned()])]);
        }
        // Neither a drawing nor data: left out, and named.
        let read = read(&diagram_deck(1, vec![]), "None.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert_eq!(read.check, [(1, vec!["a diagram couldn't come in".to_owned()])]);
    }

    #[test]
    fn a_tab_between_words_is_a_gap_and_the_words_after_it_keep_their_look() {
        let body = "<a:p><a:r><a:rPr sz=\"2000\"/><a:t>Luke 2:14\tGlory to God </a:t></a:r><a:r><a:rPr sz=\"2000\" b=\"1\"/><a:t>in the highest</a:t></a:r></a:p>";
        let deck = one_slide(&text_shape("T", "", &xfrm(0, 0, 4000000, 800000), body));
        let read = read(&deck, "Tab.pptx", 300, &mut numbered_saver(), &on).unwrap();
        let ObjectKind::Text { text, spans, .. } = &read.slides[0].objects[1].kind else { panic!("words") };
        assert_eq!(text, "Luke 2:14    Glory to God in the highest");
        let bold: String = text.chars().skip(spans[0].start).take(spans[0].end - spans[0].start).collect();
        assert_eq!((spans[0].style.weight, bold.as_str()), (Some(700), "in the highest"));
    }

    #[test]
    fn a_shape_filled_with_a_picture_comes_in_as_the_picture_or_is_named() {
        let filled =
            |id: &str| format!("<a:prstGeom prst=\"rect\"/><a:blipFill><a:blip r:embed=\"{id}\"/></a:blipFill>");
        let shapes = drawn(&xfrm(0, 0, 400000, 400000), &filled("rId1"), "", "")
            + &drawn(&xfrm(0, 0, 400000, 400000), &filled("rId2"), "Kept", "");
        let parts = vec![
            diagram_data(1, "rIdS1"),
            drawing(1, &shapes),
            rels(
                "ppt/diagrams/drawing1.xml",
                &[("rId1", "image", "../media/image1.png"), ("rId2", "image", "../media/a.svg")],
            ),
            ("ppt/media/image1.png".to_owned(), picture_bytes()),
        ];
        let read = read(&diagram_deck(1, parts), "Icon.pptx", 300, &mut numbered_saver(), &on).unwrap();
        let objects = &read.slides[0].objects;
        assert!(matches!(&objects[1].kind, ObjectKind::Image { file, .. } if file == "picture-1.png"), "{objects:?}");
        assert_eq!(words_on(&read.slides[0]), ["Kept"]);
        // (The diagram has more words than it was drawn with, which is said too.)
        assert_eq!(read.check[0].1, ["a picture couldn't be read", "some words couldn't come in"]);
    }

    #[test]
    fn a_drawing_that_holds_its_own_diagram_is_read_once() {
        let parts = vec![
            diagram_data(1, "rIdS1"),
            drawing(1, &(drawn(&xfrm(0, 0, 2000000, 800000), ROUND, "Once", "") + &diagram_frame(1).repeat(3))),
            rels(
                "ppt/diagrams/drawing1.xml",
                &[("rIdD1", "diagramData", "data1.xml"), ("rIdS1", "diagramDrawing", "drawing1.xml")],
            ),
        ];
        let read = read(&diagram_deck(1, parts), "Loop.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert_eq!(words_on(&read.slides[0]), ["Once"]);
        assert_eq!(read.check[0].1, ["a diagram couldn't come in", "some words couldn't come in"]);
    }

    #[test]
    fn words_in_a_turned_shape_turn_with_it() {
        // An arrow turned to point down, as programs save it: the words' box, which leaves the
        // arrow's head free, is given where it stands with the arrow turned.
        let turned = xfrm(0, 0, 360031, 432038).replace("<a:xfrm>", "<a:xfrm rot=\"5400000\">");
        let words_in = "<dsp:txXfrm rot=\"-5400000\"><a:off x=\"50405\" y=\"36004\"/><a:ext cx=\"259222\" cy=\"252022\"/></dsp:txXfrm>";
        let parts = vec![diagram_data(1, "rIdS1"), drawing(1, &drawn(&turned, ROUND, "Up", words_in))];
        let read = read(&diagram_deck(1, parts), "Turned.pptx", 300, &mut numbered_saver(), &on).unwrap();
        let [_, shape, words] = &read.slides[0].objects[..] else { panic!("{:?}", read.slides[0].objects) };
        assert_eq!((shape.rotation, words.rotation), (90.0, 0.0), "the words stand upright");
        let (shape, words) = (shape.frame.unwrap(), words.frame.unwrap());
        let unit = 1920.0 / 9_144_000.0;
        assert!((words.x + words.w / 2.0 - shape.x - shape.w / 2.0).abs() < 0.01);
        assert!(
            (shape.y + shape.h / 2.0 - words.y - words.h / 2.0 - 54_004.0 * unit).abs() < 0.01,
            "away from the head"
        );
    }

    pub(super) fn check_of(deck: &[u8]) -> Vec<String> {
        let read = read(deck, "Deck.pptx", 300, &mut numbered_saver(), &on).unwrap();
        read.check.into_iter().flat_map(|(_, why)| why).collect()
    }

    #[test]
    fn a_slide_some_of_whose_words_do_not_come_in_is_named_whatever_they_were_in() {
        let words = |words: &str| format!("<a:p><a:r><a:t>{words}</a:t></a:r></a:p>");
        let place = xfrm(0, 0, 4000000, 800000);
        // Words in something nobody has thought of, and in a shape with no place.
        let unknown = format!("<p:novelty><p:txBody>{}</p:txBody></p:novelty>", words("Unheard of"));
        assert_eq!(check_of(&one_slide(&unknown)), ["something couldn't come in", "some words couldn't come in"]);
        let placeless = text_shape("T", "", "", &words("Nowhere"));
        assert_eq!(check_of(&one_slide(&placeless)), ["some words couldn't come in"]);
        // What is left out on purpose isn't missed: a hidden shape, the slide's number, the date.
        let field = |kind: &str| format!("<a:p><a:fld type=\"{kind}\"><a:t>7</a:t></a:fld></a:p>");
        let on_purpose = [
            text_shape("T", "", &place, &words("Hidden")).replace("name=\"T\"", "name=\"T\" hidden=\"1\""),
            text_shape("N", "<p:ph type=\"sldNum\"/>", &place, &field("slidenum")),
            text_shape("D", "<p:ph type=\"dt\"/>", &place, &words("24 December")),
            text_shape("F", "", &place, &(field("datetime1") + &words("Said\tand read"))),
            format!(
                "<mc:AlternateContent><mc:Choice>{0}</mc:Choice><mc:Fallback>{0}</mc:Fallback></mc:AlternateContent>",
                text_shape("A", "", &place, &words("Once"))
            ),
        ];
        assert_eq!(check_of(&one_slide(&on_purpose.concat())), Vec::<String>::new());
        // Words in something else, however they came to be missing.
        let unread = "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"5\" name=\"T\"/></p:nvGraphicFramePr><p:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"9\" cy=\"9\"/></p:xfrm><a:graphic><a:graphicData><a:newer><a:t>Words</a:t></a:newer></a:graphicData></a:graphic></p:graphicFrame>";
        assert_eq!(
            check_of(&one_slide(unread)),
            ["an embedded object couldn't come in", "some words couldn't come in"]
        );
    }

    #[test]
    fn a_colour_is_tinted_and_shaded_as_light_adds_up() {
        let theme = Theme::default();
        let colours = Colours { theme: &theme, map: &HashMap::new(), placeholder: None };
        let of = |change: &str| {
            let colour = format!("<srgbClr val=\"4F81BD\">{change}</srgbClr>");
            colours.of(parse(&colour).unwrap().root_element()).unwrap()
        };
        // The two pale blues of a new table's rows in PowerPoint.
        assert_eq!(of("<tint val=\"20000\"/>"), Rgba::rgb(0xE9, 0xED, 0xF4));
        assert_eq!(of("<tint val=\"40000\"/>"), Rgba::rgb(0xD0, 0xD8, 0xE8));
        assert_eq!((of("<tint val=\"100000\"/>"), of("<shade val=\"100000\"/>")), (of(""), of("")));
        assert_eq!((of("<tint val=\"0\"/>"), of("<shade val=\"0\"/>")), (Rgba::WHITE, Rgba::BLACK));
    }

    #[test]
    fn an_equation_comes_in_as_its_picture_or_as_its_letters() {
        let place = xfrm(0, 0, 4000000, 800000);
        let equation = "<a14:m xmlns:a14=\"a14\"><m:oMathPara xmlns:m=\"m\"><m:oMath><m:r><m:t>x=3</m:t></m:r></m:oMath></m:oMathPara></a14:m>";
        let body = format!("<a:p><a:r><a:t>So </a:t></a:r>{equation}<a:r><a:t> here</a:t></a:r></a:p>");
        let shape = text_shape("Sum", "", &place, &body);
        let alone = read(&one_slide(&shape), "Sum.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert_eq!(words_on(&alone.slides[0]), ["So x=3 here"]);
        assert_eq!(alone.check, [(1, vec!["an equation came in as plain letters".to_owned()])]);
        // As programs save it: the words with the equation, and a picture of them all.
        let pictured = text_shape(
            "Sum",
            "",
            &(place + "<a:prstGeom prst=\"rect\"/><a:blipFill><a:blip r:embed=\"rId2\"/></a:blipFill>"),
            "<a:p><a:r><a:t> </a:t></a:r></a:p>",
        );
        let both = format!(
            "<mc:AlternateContent><mc:Choice Requires=\"a14\">{shape}</mc:Choice><mc:Fallback>{pictured}</mc:Fallback></mc:AlternateContent>"
        );
        let deck = frame(
            &[(String::new(), slide("", "", &both), vec![("rId2", "image", "../media/image1.png")])],
            vec![("ppt/media/image1.png".to_owned(), picture_bytes())],
        );
        let read = read(&deck, "Sum.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert!(matches!(read.slides[0].objects[1].kind, ObjectKind::Image { .. }), "{:?}", read.slides[0].objects);
        assert_eq!(read.check, [(1, vec!["an equation came in as its picture".to_owned()])]);
    }

    fn group(xfrm_attrs: &str, fill: &str, shapes: &str) -> String {
        format!(
            "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"9\" name=\"G\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm{xfrm_attrs}><a:off x=\"1000000\" y=\"1000000\"/><a:ext cx=\"2000000\" cy=\"1000000\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"2000000\" cy=\"1000000\"/></a:xfrm>{fill}</p:grpSpPr>{shapes}</p:grpSp>"
        )
    }

    #[test]
    fn a_groups_turn_and_flip_and_fill_reach_its_shapes() {
        // A box of 400,000 by 400,000 in the group's top left corner, with words.
        let shape = "<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"Box\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"400000\" cy=\"400000\"/></a:xfrm><a:prstGeom prst=\"rtTriangle\"/><a:grpFill/></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:t>Go</a:t></a:r></a:p></p:txBody></p:sp>";
        let unit = 1920.0 / 9_144_000.0;
        let red = "<a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill>";
        // Where the box's middle comes to, how the shape is turned and flipped, how the words are.
        for (attrs, middle, turned, flips, words_turned) in [
            ("", (1200000, 1200000), 0.0, (false, false), 0.0),
            (" rot=\"5400000\"", (2300000, 700000), 90.0, (false, false), 90.0),
            (" flipH=\"1\"", (2800000, 1200000), 0.0, (true, false), 0.0),
            (" flipV=\"1\"", (1200000, 1800000), 0.0, (false, true), 180.0),
        ] {
            let read = read(&one_slide(&group(attrs, red, shape)), "G.pptx", 300, &mut numbered_saver(), &on).unwrap();
            let [_, shape, words] = &read.slides[0].objects[..] else { panic!("{:?}", read.slides[0].objects) };
            for object in [shape, words] {
                let f = object.frame.unwrap();
                let at = [f.x + f.w / 2.0, f.y + f.h / 2.0].map(|v| (f64::from(v) / unit / 100.0).round() as i64 * 100);
                assert_eq!((at[0], at[1]), middle, "{attrs}");
            }
            assert_eq!(shape.fill, Some(Rgba::rgb(255, 0, 0)), "the group's fill");
            assert_eq!(
                (shape.rotation, (shape.flip_h, shape.flip_v), words.rotation),
                (turned, flips, words_turned),
                "{attrs}"
            );
            assert!(!words.flip_h && !words.flip_v, "words are never mirrored");
        }
    }

    #[test]
    fn a_line_with_a_gradient_is_drawn_in_its_first_colour() {
        let line = format!(
            "<p:cxnSp><p:nvCxnSpPr><p:cNvPr id=\"3\" name=\"L\"/></p:nvCxnSpPr><p:spPr>{}<a:ln w=\"25400\"><a:gradFill><a:gsLst><a:gs pos=\"0\"><a:srgbClr val=\"00FF00\"/></a:gs><a:gs pos=\"100000\"><a:srgbClr val=\"0000FF\"/></a:gs></a:gsLst></a:gradFill></a:ln></p:spPr></p:cxnSp>",
            xfrm(0, 0, 1000000, 0)
        );
        let read = read(&one_slide(&line), "L.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert_eq!(read.slides[0].objects.get(1).and_then(|o| o.fill), Some(Rgba::rgb(0, 255, 0)));
    }

    #[test]
    fn a_picture_comes_from_the_part_that_names_it() {
        // The theme's background and the layout's title are each filled with their own "rId7";
        // the slide has an "rId7" of its own, which is another picture.
        let plain = one_slide(&text_shape("T", "<p:ph type=\"title\"/>", "", "<a:p><a:r><a:t>Hi</a:t></a:r></a:p>"));
        let filled = "<a:blipFill><a:blip r:embed=\"rId7\"/></a:blipFill>";
        let parts = unzip_all(&plain).into_iter().map(|(name, bytes)| {
            let xml = String::from_utf8(bytes).unwrap();
            let link = |to: &str| {
                xml.replace(
                    "</Relationships>",
                    &format!(
                        "<Relationship Id=\"rId7\" Type=\"{REL}/image\" Target=\"../media/{to}\"/></Relationships>"
                    ),
                )
            };
            let xml = match name.as_str() {
                "ppt/theme/theme1.xml" => xml
                    .replace("<a:theme ", &format!("<a:theme xmlns:r=\"{REL}\" "))
                    .replace("<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>", filled),
                "ppt/slideLayouts/slideLayout1.xml" => {
                    xml.replacen("</a:xfrm></p:spPr>", &format!("</a:xfrm>{filled}</p:spPr>"), 1)
                }
                "ppt/slideLayouts/_rels/slideLayout1.xml.rels" => link("layout.png"),
                "ppt/slides/_rels/slide1.xml.rels" => link("slide.png"),
                "ppt/slideMasters/_rels/slideMaster1.xml.rels" => link("master.png"),
                _ => xml,
            };
            (name, xml.into_bytes())
        });
        // Each picture's one byte says which it is.
        let mut parts: Vec<_> = parts.collect();
        parts.push(rels("ppt/theme/theme1.xml", &[("rId7", "image", "../media/theme.png")]));
        for name in ["theme", "layout", "slide", "master"] {
            parts.push((format!("ppt/media/{name}.png"), name.as_bytes().to_vec()));
        }
        let mut save =
            |bytes: &[u8], _: &str, _: Option<[f32; 4]>| Ok((String::from_utf8_lossy(bytes).into_owned(), 1));
        let read = read(&zipped(&parts), "P.pptx", 300, &mut save, &on).unwrap();
        let files: Vec<&str> = read.slides[0]
            .objects
            .iter()
            .filter_map(|o| match &o.kind {
                ObjectKind::Image { file, .. } => Some(file.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(files, ["theme", "layout"]);
    }

    #[test]
    fn words_written_down_or_up_the_side_of_a_box_are_turned() {
        let shape = |attrs: &str| {
            text_shape("T", "", &xfrm(1000000, 1000000, 400000, 2000000), "<a:p><a:r><a:t>Side</a:t></a:r></a:p>")
                .replace(
                    "<a:bodyPr/>",
                    &format!("<a:bodyPr {attrs} lIns=\"0\" tIns=\"127000\" rIns=\"0\" bIns=\"0\"/>"),
                )
        };
        let unit = 1920.0 / 9_144_000.0;
        for (attrs, turned, size, margin_at) in [
            ("", 0.0, (400000, 2000000), 1),
            ("vert=\"vert\"", 90.0, (2000000, 400000), 0),
            ("vert=\"vert270\"", 270.0, (2000000, 400000), 2),
            ("rot=\"10800000\"", 180.0, (400000, 2000000), 1),
        ] {
            let read = read(&one_slide(&shape(attrs)), "V.pptx", 300, &mut numbered_saver(), &on).unwrap();
            let words = &read.slides[0].objects[1];
            let f = words.frame.unwrap();
            let emu = |v: f32| (f64::from(v) / unit / 100.0).round() as i64 * 100;
            assert_eq!((words.rotation, (emu(f.w), emu(f.h))), (turned, size), "{attrs}");
            assert_eq!((emu(f.x + f.w / 2.0), emu(f.y + f.h / 2.0)), (1200000, 2000000), "{attrs}: the same middle");
            let margins = text_of(words).1.margins.unwrap();
            assert_eq!(margins.iter().position(|m| *m > 0.0), Some(margin_at), "{attrs}: {margins:?}");
        }
    }

    fn grouped(flips: &str, shapes: &str) -> String {
        format!(
            "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"30\" name=\"G\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm {flips}>\
             <a:off x=\"0\" y=\"0\"/><a:ext cx=\"4000000\" cy=\"4000000\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"4000000\" cy=\"4000000\"/>\
             </a:xfrm></p:grpSpPr>{shapes}</p:grpSp>"
        )
    }

    #[test]
    fn a_mirrored_group_does_not_turn_words_written_down_their_side_over() {
        let down = |turn: &str| {
            text_shape("T", "", &xfrm(0, 0, 800000, 2000000), "<a:p><a:r><a:t>Down</a:t></a:r></a:p>")
                .replace("<a:bodyPr/>", "<a:bodyPr vert=\"vert\"/>")
                .replace("<a:xfrm>", &format!("<a:xfrm {turn}>"))
        };
        let turned = |flips: &str, turn: &str| {
            let deck = one_slide(&grouped(flips, &down(turn)));
            let read = read(&deck, "G.pptx", 300, &mut numbered_saver(), &on).unwrap();
            read.slides[0].objects.last().unwrap().rotation.rem_euclid(360.0)
        };
        assert_eq!(turned("", ""), 90.0);
        assert_eq!(turned("flipH=\"1\"", ""), 90.0, "still read downwards");
        assert_eq!(turned("flipV=\"1\"", ""), 270.0, "upside down");
        // The shape's own turn goes the other way, its words' doesn't.
        assert_eq!(turned("flipH=\"1\"", "rot=\"1800000\""), 60.0);
    }

    #[test]
    fn a_box_whose_words_are_turned_in_it_stands_as_it_is() {
        let fill = "<a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill>";
        let shape = text_shape("T", "", &(xfrm(0, 0, 2000000, 800000) + fill), "<a:p><a:r><a:t>Lean</a:t></a:r></a:p>")
            .replace("<p:cNvSpPr/>", "<p:cNvSpPr txBox=\"1\"/>");
        for (body, turn) in
            [("rot=\"2700000\"", 45.0), ("rot=\"5400000\"", 90.0), ("rot=\"5400000\" vert=\"vert\"", 180.0)]
        {
            let shape = shape.replace("<a:bodyPr/>", &format!("<a:bodyPr {body}/>"));
            let read = read(&one_slide(&shape), "B.pptx", 300, &mut numbered_saver(), &on).unwrap();
            let [_, under, words] = &read.slides[0].objects[..] else { panic!("{:?}", read.slides[0].objects) };
            assert_eq!((under.fill, under.rotation), (Some(Rgba::rgb(255, 0, 0)), 0.0));
            assert_eq!((words.fill, words.rotation), (None, turn));
        }
    }

    #[test]
    fn a_picture_in_a_tables_cell_does_not_stand_for_the_table() {
        let table = "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"5\" name=\"Table\"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>\
             <p:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"4000000\" cy=\"2000000\"/></p:xfrm><a:graphic><a:graphicData uri=\"t\"><a:tbl><a:tblGrid><a:gridCol w=\"4000000\"/></a:tblGrid>\
             <a:tr h=\"2000000\"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>Cell</a:t></a:r></a:p></a:txBody>\
             <a:tcPr><a:blipFill><a:blip r:embed=\"rId2\"/><a:stretch/></a:blipFill></a:tcPr></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>";
        let deck = frame(
            &[(String::new(), slide("", "", table), vec![("rId2", "image", "../media/image1.png")])],
            vec![("ppt/media/image1.png".to_owned(), picture_bytes())],
        );
        assert!(!check_of(&deck).iter().any(|why| why.contains("came in as its picture")), "{:?}", check_of(&deck));
    }

    #[test]
    fn a_picture_in_an_outline_that_is_its_whole_box_is_that_picture() {
        let shape = |last: &str| {
            let point = |step: &str, x: i64, y: i64| format!("<a:{step}><a:pt x=\"{x}\" y=\"{y}\"/></a:{step}>");
            let path = point("moveTo", 0, 0) + &point("lnTo", 500, 0) + &point("lnTo", 500, 300) + last;
            let fill = "<a:blipFill><a:blip r:embed=\"rId2\"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>";
            let outline = format!(
                "<a:custGeom><a:pathLst><a:path w=\"500\" h=\"300\">{path}<a:close/></a:path></a:pathLst></a:custGeom>"
            );
            let shape = format!(
                "<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"Freeform 2\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}{outline}{fill}</p:spPr></p:sp>",
                xfrm(0, 0, 5000000, 3000000)
            );
            check_of(&frame(
                &[(String::new(), slide("", "", &shape), vec![("rId2", "image", "../media/image1.png")])],
                vec![("ppt/media/image1.png".to_owned(), picture_bytes())],
            ))
        };
        assert_eq!(shape("<a:lnTo><a:pt x=\"0\" y=\"300\"/></a:lnTo>"), Vec::<String>::new());
        assert!(!is_whole_box(parse("<g><pathLst><path w=\"5\" h=\"3\"><moveTo><pt x=\"0\" y=\"0\"/></moveTo><lnTo><pt x=\"5\" y=\"0\"/></lnTo><lnTo><pt x=\"5\" y=\"3\"/></lnTo><close/></path></pathLst></g>").unwrap().root_element()), "a triangle");
    }

    #[test]
    fn words_typed_where_the_date_goes_come_in_and_the_date_itself_does_not() {
        let date = |words: &str| {
            let shape =
                text_shape("D", "<p:ph type=\"dt\"/>", &xfrm(0, 0, 2000000, 400000), &format!("<a:p>{words}</a:p>"));
            let read = read(&one_slide(&shape), "D.pptx", 300, &mut numbered_saver(), &on).unwrap();
            assert!(read.check.is_empty(), "{:?}", read.check);
            read.slides[0].objects.iter().filter(|o| matches!(o.kind, ObjectKind::Text { .. })).count()
        };
        assert_eq!(date("<a:r><a:t>Harvest Sunday</a:t></a:r>"), 1);
        assert_eq!(date("<a:fld type=\"datetime1\"><a:t>1/1/2026</a:t></a:fld>"), 0);
        assert_eq!(
            date("<a:r><a:t>Harvest Sunday </a:t></a:r><a:fld type=\"datetime1\"><a:t>1/1/2026</a:t></a:fld>"),
            1
        );
    }

    #[test]
    fn a_number_that_is_none_is_not_taken() {
        let of = |value: &str| num(parse(&format!("<a at=\"{value}\"/>")).unwrap().root_element(), "at");
        assert_eq!([of("NaN"), of("inf"), of("-infinity"), of("NaN%"), of("1e400")], [None; 5]);
        assert_eq!([of("5"), of("5%"), of("1in")], [Some(5.0), Some(5_000.0), Some(914_400.0)]);
    }

    #[test]
    fn a_line_with_a_turn_of_its_own_is_turned() {
        let line = format!(
            "<p:cxnSp><p:nvCxnSpPr><p:cNvPr id=\"4\" name=\"L\"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr>{}<a:ln w=\"12700\"><a:solidFill><a:srgbClr val=\"000000\"/></a:solidFill></a:ln></p:spPr></p:cxnSp>",
            xfrm(0, 0, 1000000, 0).replace("<a:xfrm>", "<a:xfrm rot=\"5400000\">")
        );
        let read = read(&one_slide(&line), "L.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert_eq!(read.slides[0].objects.last().unwrap().rotation, 90.0);
    }

    #[test]
    fn a_diagrams_words_of_too_many_lines_and_a_links_endless_name_are_let_go() {
        let data = String::from_utf8(diagram_data(1, "none").1).unwrap();
        let first = data.find("<a:t>").unwrap() + 5;
        let long = format!("{}{}{}", &data[..first], "x\n".repeat(30_000), &data[first..]);
        let links = vec![("rIdD1", "diagramData", "../diagrams/data1.xml")];
        let deck = frame(
            &[(String::new(), slide("", "", &diagram_frame(1)), links)],
            vec![("ppt/diagrams/data1.xml".to_owned(), long.into_bytes())],
        );
        assert_eq!(read(&deck, "D.pptx", 300, &mut numbered_saver(), &on).unwrap().slides[0].objects.len(), 1);
        let fill = format!("<a:blipFill {NS}><a:blip r:embed=\"{}\"/></a:blipFill>", "r".repeat(100_000));
        let theme = Theme {
            colors: HashMap::new(),
            major: String::new(),
            minor: String::new(),
            path: String::new(),
            ..Theme::default()
        };
        let colours = Colours { theme: &theme, map: &HashMap::new(), placeholder: None };
        let Some(Fill::Picture(id, _)) = read_fill_element(parse(&fill).unwrap().root_element(), &colours) else {
            panic!("a picture")
        };
        assert!(id.is_empty());
    }

    /// A background in a pattern, and a red picture twice in two tones and once as it is: each kept
    /// once, in the colours it has on the slide.
    #[test]
    fn patterns_and_pictures_with_changed_colours_are_kept_as_they_look() {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let red = image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]));
        red.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let colour = |name: &str, hex: &str| format!("<a:{name}><a:srgbClr val=\"{hex}\"/></a:{name}>");
        let pattern = colour("fgClr", "0000FF") + &colour("bgClr", "FFFF00");
        let background = format!("<p:bg><p:bgPr><a:pattFill prst=\"dkVert\">{pattern}</a:pattFill></p:bgPr></p:bg>");
        let picture = |change: &str| {
            let place = xfrm(0, 0, 1000000, 1000000);
            format!(
                "<p:pic><p:nvPicPr><p:cNvPr id=\"4\" name=\"P\"/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId2\">{change}</a:blip></p:blipFill><p:spPr>{place}<a:prstGeom prst=\"rect\"/></p:spPr></p:pic>"
            )
        };
        let two = "<a:duotone><a:prstClr val=\"black\"/><a:srgbClr val=\"00FF00\"/></a:duotone>";
        let shapes = picture(two) + &picture("") + &picture(two);
        let deck = frame(
            &[(String::new(), slide("", &background, &shapes), vec![("rId2", "image", "../media/image1.png")])],
            vec![("ppt/media/image1.png".to_owned(), bytes.into_inner())],
        );
        let mut kept = Vec::new();
        let mut save = |bytes: &[u8], ending: &str, _: Option<[f32; 4]>| {
            kept.push(image::load_from_memory(bytes).unwrap().into_rgba8());
            Ok((format!("p{}.{ending}", kept.len()), bytes.len() as u64))
        };
        let read = read(&deck, "T.pptx", 300, &mut save, &on).unwrap();
        assert!(read.check.is_empty(), "{:?}", read.check);
        let file = |object: &Object| match &object.kind {
            ObjectKind::Image { file, .. } => file.clone(),
            other => panic!("{other:?}"),
        };
        let files: Vec<_> = read.slides[0].objects.iter().map(file).collect();
        assert_eq!(files, ["p1.png", "p2.png", "p3.png", "p2.png"]);
        let first = |of: usize| kept[of].get_pixel(0, 0).0;
        assert_eq!((first(1), first(2)), ([0, 76, 0, 255], [255, 0, 0, 255]));
        assert_eq!((first(0), kept[0].get_pixel(4, 0).0), ([0, 0, 255, 255], [255, 255, 0, 255]));
        assert_eq!(kept[0].dimensions(), (1920, 1080));
    }

    /// A photo its camera held on its side: changed or repeated, it stands as it does by itself.
    #[test]
    fn a_photo_turned_by_its_camera_stands_upright_when_it_is_changed_or_repeated() {
        // 40 wide and 20 high in the file, dark on its left; upright 20 by 40, dark at the top.
        let photo = image::RgbImage::from_fn(40, 20, |x, _| image::Rgb([if x < 20 { 0 } else { 255 }; 3]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        photo.write_to(&mut bytes, image::ImageFormat::Jpeg).unwrap();
        let mut bytes = bytes.into_inner();
        let note = b"\xff\xe1\0\x22Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        bytes.splice(2..2, note.iter().copied());
        let tile = "<a:tile sx=\"100000\" sy=\"100000\" algn=\"tl\"/>";
        let background = format!(
            "<p:bg><p:bgPr><a:blipFill><a:blip r:embed=\"rId2\"/>{tile}</a:blipFill><a:effectLst/></p:bgPr></p:bg>"
        );
        let grey = format!(
            "<p:pic><p:nvPicPr><p:cNvPr id=\"3\" name=\"P\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId2\"><a:grayscl/></a:blip><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{}</p:spPr></p:pic>",
            xfrm(0, 0, 1000000, 2000000)
        );
        let deck = frame(
            &[(String::new(), slide("", &background, &grey), vec![("rId2", "image", "../media/image1.jpg")])],
            vec![("ppt/media/image1.jpg".to_owned(), bytes)],
        );
        let mut kept = Vec::new();
        let mut save = |bytes: &[u8], ending: &str, _: Option<[f32; 4]>| {
            kept.push(image::load_from_memory(bytes).unwrap().into_rgb8());
            Ok((format!("p{}.{ending}", kept.len()), bytes.len() as u64))
        };
        let read = read(&deck, "T.pptx", 300, &mut save, &on).unwrap();
        assert!(read.check.is_empty(), "{:?}", read.check);
        let [repeated, changed] = &kept[..] else { panic!("{} pictures", kept.len()) };
        assert_eq!(changed.dimensions(), (20, 40));
        assert!(changed.get_pixel(10, 5)[0] < 60 && changed.get_pixel(10, 35)[0] > 200);
        // (Each of its dots is two units, so one is 40 wide and 80 high.)
        let across = [5, 35, 45, 75].map(|x| repeated.get_pixel(x, 10)[0]);
        assert!(across.iter().all(|dot| *dot < 60) && repeated.get_pixel(5, 70)[0] > 200, "{across:?}");
    }

    #[test]
    fn a_picture_repeated_over_the_slide_is_drawn_repeated() {
        // Four dots, black and white by turns, at 96 to the inch on a slide of 10 inches, 1920 units.
        let small = image::RgbaImage::from_fn(2, 2, |x, y| {
            image::Rgba(if (x + y) % 2 == 0 { [0, 0, 0, 255] } else { [255; 4] })
        });
        let mut bytes = std::io::Cursor::new(Vec::new());
        small.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let background = "<p:bg><p:bgPr><a:blipFill><a:blip r:embed=\"rId2\"/><a:tile tx=\"0\" ty=\"0\" sx=\"1000000\" sy=\"1000000\" flip=\"none\" algn=\"tl\"/></a:blipFill><a:effectLst/></p:bgPr></p:bg>";
        let deck = frame(
            &[(String::new(), slide("", background, ""), vec![("rId2", "image", "../media/image1.png")])],
            vec![("ppt/media/image1.png".to_owned(), bytes.into_inner())],
        );
        let mut kept = Vec::new();
        let mut save = |bytes: &[u8], ending: &str, _: Option<[f32; 4]>| {
            kept.push(bytes.to_vec());
            Ok((format!("p.{ending}"), bytes.len() as u64))
        };
        let read = read(&deck, "T.pptx", 300, &mut save, &on).unwrap();
        assert!(read.check.is_empty(), "{:?}", read.check);
        let drawn = image::load_from_memory(&kept[0]).unwrap().into_rgba8();
        assert_eq!(drawn.dimensions(), (1920, 1080));
        // Ten times as large as it is: 2 dots are 40 units, one tile 40 wide.
        let dark = |x: u32, y: u32| drawn.get_pixel(x, y)[0] < 128;
        assert_eq!(
            [dark(3, 3), dark(37, 3), dark(43, 3), dark(3, 37), dark(1883, 1043)],
            [true, false, true, false, true]
        );
        assert_eq!(dots_an_inch(b"\x89PNG....pHYs\0\0\x0b\x13\0\0\x0b\x13\x01").map(f64::round), [72.0, 72.0]);
        let mirrored = repeat(
            image::RgbaImage::from_fn(2, 1, |x, _| image::Rgba([x as u8 * 255; 4])),
            [4, 1],
            [2.0, 1.0],
            [0.0, 0.0],
            [true, false],
        );
        assert_eq!(mirrored.pixels().map(|p| p[0]).collect::<Vec<_>>(), [0, 255, 255, 0]);
    }

    /// What a picture repeated behind a slide so high comes to.
    fn repeated_behind(cy: usize, picture: &image::RgbaImage, cut: &str, tile: &str) -> image::RgbaImage {
        let mut bytes = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let background = format!(
            "<p:bg><p:bgPr><a:blipFill><a:blip r:embed=\"rId2\"/>{cut}<a:tile {tile}/></a:blipFill><a:effectLst/></p:bgPr></p:bg>"
        );
        let deck = frame_so_high(
            cy,
            &[(String::new(), slide("", &background, ""), vec![("rId2", "image", "../media/image1.png")])],
            vec![("ppt/media/image1.png".to_owned(), bytes.into_inner())],
        );
        let mut kept = Vec::new();
        let mut save = |bytes: &[u8], ending: &str, _: Option<[f32; 4]>| {
            kept.push(bytes.to_vec());
            Ok((format!("p.{ending}"), bytes.len() as u64))
        };
        let read = read(&deck, "T.pptx", 300, &mut save, &on).unwrap();
        assert!(read.check.is_empty(), "{:?}", read.check);
        image::load_from_memory(&kept[0]).unwrap().into_rgba8()
    }

    #[test]
    fn a_repeated_background_starts_at_the_corner_of_the_decks_own_slide() {
        // As large as a slide of 4 to 3, which stands from 240 to 1680 of ours: dark on its left.
        let picture = image::RgbaImage::from_fn(960, 720, |x, _| image::Rgba([if x < 480 { 0 } else { 255 }; 4]));
        let picture = image::RgbaImage::from_fn(960, 720, |x, y| {
            let [r, g, b, _] = picture.get_pixel(x, y).0;
            image::Rgba([r, g, b, 255])
        });
        let drawn = repeated_behind(6_858_000, &picture, "", "algn=\"tl\"");
        let dark = |x: u32| drawn.get_pixel(x, 500)[0] < 128;
        assert_eq!(
            [dark(230), dark(250), dark(950), dark(970), dark(1670), dark(1690)],
            [false, true, true, false, false, true]
        );
    }

    #[test]
    fn a_cut_picture_that_is_repeated_keeps_its_last_column() {
        let picture = image::RgbaImage::from_fn(10, 10, |x, _| image::Rgba([if x == 9 { 255 } else { 0 }, 0, 0, 255]));
        let tile = "sx=\"1000000\" sy=\"1000000\" algn=\"tl\"";
        let drawn = repeated_behind(5_143_500, &picture, "<a:srcRect t=\"10000\"/>", tile);
        // Each dot is 20 units wide.
        let red = |x: u32| drawn.get_pixel(x, 5)[0] > 128;
        assert_eq!([red(170), red(190), red(210), red(370), red(390)], [false, true, false, false, true]);
    }

    #[test]
    fn a_picture_that_is_repeated_is_never_made_larger_than_it_is() {
        // One dot high and very wide, each repeated 200 units high: enlarged first, it took 16
        // bytes for each of its dots 200 times over.
        let wide = image::RgbaImage::from_pixel(2_000_000, 1, image::Rgba([9, 9, 9, 255]));
        let drawn = repeat(wide, [4, 4], [4_000_000.0, 200.0], [0.0, 0.0], [false, false]);
        assert!(drawn.pixels().all(|dot| dot.0 == [9, 9, 9, 255]));
        // Far smaller than it is: the mean of its dots, not one of them.
        let fine = image::RgbaImage::from_fn(200, 200, |x, _| image::Rgba([(x % 2) as u8 * 255; 4]));
        let drawn = repeat(fine, [8, 8], [4.0, 4.0], [0.0, 0.0], [false, false]);
        assert!(drawn.pixels().all(|dot| (120..=135).contains(&dot[3])), "{:?}", drawn.get_pixel(3, 3));
    }

    #[test]
    fn words_only_the_older_form_has_do_not_stand_for_others_that_are_missing() {
        let picture = format!(
            "<p:pic><p:nvPicPr><p:cNvPr id=\"7\" name=\"P\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId2\"/></p:blipFill><p:spPr>{}</p:spPr></p:pic>",
            xfrm(0, 0, 1000000, 1000000)
        );
        let said =
            |place: &str, words: &str| text_shape("T", "", place, &format!("<a:p><a:r><a:t>{words}</a:t></a:r></a:p>"));
        let newer = "<p:contentPart r:id=\"rId9\"/>";
        for older in [picture.clone(), String::new()] {
            let shapes = format!(
                "<mc:AlternateContent><mc:Choice Requires=\"x\">{newer}</mc:Choice><mc:Fallback>{older}{}</mc:Fallback></mc:AlternateContent>{}",
                said(&xfrm(0, 0, 4000000, 800000), "This chart is not available"),
                said("", "chart")
            );
            let deck = frame(
                &[(String::new(), slide("", "", &shapes), vec![("rId2", "image", "../media/image1.png")])],
                vec![("ppt/media/image1.png".to_owned(), picture_bytes())],
            );
            assert!(check_of(&deck).iter().any(|why| why == "some words couldn't come in"), "{:?}", check_of(&deck));
        }
    }

    #[test]
    fn a_shape_too_far_away_for_a_slide_is_left_out_and_named() {
        // By the size its group is made larger: each number is one a file may have.
        let place = xfrm(0, 0, 1000000, 1000000).replace("x=\"0\"", "x=\"1e11\"");
        let shape = group("", "", &text_shape("T", "", &place, "<a:p><a:r><a:t>Far</a:t></a:r></a:p>"))
            .replace("<a:chExt cx=\"2000000\"", "<a:chExt cx=\"1\"");
        let read = read(&one_slide(&shape), "F.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert_eq!(read.slides[0].objects.len(), 1);
        assert_eq!(read.check[0].1, ["something couldn't come in", "some words couldn't come in"]);
    }

    #[test]
    fn a_pictures_box_with_no_picture_in_it_is_no_loss_and_one_with_a_drawing_is() {
        let of = |blip: &str| {
            let picture = format!(
                "<p:pic><p:nvPicPr><p:cNvPr id=\"7\" name=\"P\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill>{blip}</p:blipFill><p:spPr>{}</p:spPr></p:pic>",
                xfrm(0, 0, 1000000, 1000000)
            );
            check_of(&one_slide(&picture))
        };
        let unread = ["a picture couldn't be read"];
        assert_eq!(of("<a:blip/>"), Vec::<String>::new());
        assert_eq!(of("<a:blip r:embed=\"rId9\"/>"), unread);
        assert_eq!(of("<a:blip r:link=\"rId9\"/>"), unread);
        let drawing =
            "<a:blip><a:extLst><a:ext><v:svgBlip xmlns:v=\"v\" r:embed=\"rId9\"/></a:ext></a:extLst></a:blip>";
        assert_eq!(of(drawing), unread);
    }

    #[test]
    fn a_slide_of_numbers_past_all_reason_can_be_saved_and_read_again() {
        let words = "<a:p><a:r><a:t>Words</a:t></a:r></a:p>";
        let red = "<a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill>";
        let black = "<a:srgbClr val=\"000000\"/>";
        let place = xfrm(0, 0, 2000000, 800000);
        let turned = place.replace("<a:xfrm>", "<a:xfrm rot=\"1e300\">");
        let form = "<a:prstGeom prst=\"rect\"/>";
        let sweep = "<a:gradFill><a:gsLst><a:gs pos=\"0\"><a:srgbClr val=\"FF0000\"/></a:gs><a:gs pos=\"100000\"><a:srgbClr val=\"0000FF\"/></a:gs></a:gsLst><a:lin ang=\"1e300\"/></a:gradFill>";
        let far = xfrm(0, 0, 2000000, 800000).replace("x=\"0\"", "x=\"1e41\"").replace("cx=\"2000000\"", "cx=\"1e41\"");
        // Two groups that each make what is in them larger by 1e24, and one that turns over about its own far middle.
        let group_of = |attrs: &str, off: &str, size: &str, inner: &str, within: &str| {
            format!(
                "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"9\" name=\"G\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm{attrs}><a:off x=\"{off}\" y=\"0\"/><a:ext cx=\"{size}\" cy=\"{size}\"/>\
                 <a:chOff x=\"{off}\" y=\"0\"/><a:chExt cx=\"{inner}\" cy=\"{inner}\"/></a:xfrm></p:grpSpPr>{within}</p:grpSp>"
            )
        };
        let at_nought = xfrm(0, 0, 0, 0);
        let still = text_shape("N", "", &format!("{at_nought}{form}{red}"), "<a:p/>");
        let over = group_of(" flipH=\"1\"", "1e12", "1000", "1000", &still);
        let nested = group_of("", "0", "1e12", "1e-12", &group_of("", "0", "1e12", "1e-12", &over));
        let shapes = [
            text_shape("A", "", &format!("{turned}{form}{red}"), words),
            text_shape(
                "R",
                "",
                &format!(
                    "{place}<a:prstGeom prst=\"roundRect\"><a:avLst><a:gd name=\"adj\" fmla=\"val nan\"/></a:avLst></a:prstGeom>{red}"
                ),
                "<a:p/>",
            ),
            text_shape(
                "S",
                "",
                &format!(
                    "{place}{form}{red}<a:effectLst><a:outerShdw blurRad=\"1e300\" dist=\"1e12\" dir=\"1e300\">{black}</a:outerShdw></a:effectLst>"
                ),
                words,
            ),
            text_shape("B", "", &format!("{place}{form}{red}<a:ln w=\"1e300\">{red}</a:ln>"), words),
            text_shape("C", "", &format!("{place}{form}{sweep}"), words),
            text_shape("D", "", &place, words)
                .replace("<a:bodyPr/>", "<a:bodyPr rot=\"1e300\" lIns=\"1e300\" tIns=\"-1e300\"/>"),
            text_shape("E", "", &place, &words.replace("<a:r>", "<a:r><a:rPr sz=\"1e300\" spc=\"1e300\"/>")),
            group(" rot=\"5400000\" flipH=\"1\"", "", &text_shape("F", "", &format!("{far}{form}{red}"), "<a:p/>")),
            nested,
            group(" rot=\"1e300\"", "", &text_shape("G", "", &format!("{place}{form}{red}"), "<a:p/>")),
        ];
        let read = read(&one_slide(&shapes.concat()), "N.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert!(read.slides[0].objects.len() > 6, "{:?}", read.slides[0].objects);
        for object in &read.slides[0].objects {
            let saved = serde_json::to_string(object).unwrap();
            let again = serde_json::from_str::<Object>(&saved);
            assert!(again.is_ok_and(|again| again == *object), "{saved}");
        }
    }

    #[test]
    fn the_edge_of_a_clear_picture_that_is_repeated_does_not_darken() {
        // White where it is solid; black, but clear, beside it.
        let logo = image::RgbaImage::from_fn(4, 1, |x, _| image::Rgba(if x < 2 { [255; 4] } else { [0; 4] }));
        let drawn = repeat(logo, [40, 4], [40.0, 4.0], [0.0, 0.0], [false, false]);
        let seen: Vec<_> = drawn.pixels().filter(|dot| dot[3] > 0).collect();
        assert!(seen.len() < 160 && seen.iter().any(|dot| dot[3] < 255));
        assert!(seen.iter().all(|dot| dot[0] >= 250), "{seen:?}");
    }

    #[test]
    fn a_diagrams_parts_are_counted_each_time_they_are_read() {
        // The data read for one frame after another, all remark: its bytes count each time.
        let data = String::from_utf8(diagram_data(1, "none").1).unwrap();
        let padded = data.replace("<dgm:ptLst>", &format!("<!--{}--><dgm:ptLst>", "x".repeat(100_000)));
        let frames = diagram_frame(1).repeat(20);
        let links = vec![("rIdD1", "diagramData", "../diagrams/data1.xml")];
        let deck = frame(
            &[(String::new(), slide("", "", &frames), links)],
            vec![("ppt/diagrams/data1.xml".to_owned(), padded.clone().into_bytes())],
        );
        let (all, held) = read_counted(&deck, MOST, &on);
        assert_eq!(all.unwrap().slides[0].objects.len(), 41);
        assert!(held.bytes > 2_000_000, "{held:?}");
        assert_eq!(read_counted(&deck, Amounts { bytes: 1_000_000, ..MOST }, &on).0.unwrap_err(), TOO_MUCH);
    }

    #[test]
    fn a_diagrams_words_are_taken_once_with_their_breaks() {
        let data = String::from_utf8(diagram_data(1, "none").1).unwrap();
        // Points inside a point's words aren't points: words deep in them come once at most.
        let nested = (0..10).fold("<a:t>deep</a:t>".to_owned(), |inside, n| {
            format!("<dgm:pt modelId=\"n{n}\"><dgm:t><a:p><a:r>{inside}</a:r></a:p></dgm:t></dgm:pt>")
        });
        let nested = data.replace("<dgm:ptLst>", &format!("<dgm:ptLst>{nested}"));
        assert!(!diagram_words(&parse(&nested).unwrap()).iter().any(|point| point.lines.concat().contains("deep")));
        // A break is a new line, and words on the arrow between two points are missed.
        let broken = data
            .replace("<a:t>Second</a:t></a:r>", "<a:t>John 3:16</a:t></a:r><a:br/><a:r><a:t>For God</a:t></a:r>")
            .replace("<dgm:ptLst>", "<dgm:ptLst><dgm:pt modelId=\"s\" type=\"sibTrans\"><dgm:t><a:p><a:r><a:t>then</a:t></a:r></a:p></dgm:t></dgm:pt>");
        let deck = diagram_deck(1, vec![("ppt/diagrams/data1.xml".to_owned(), broken.clone().into_bytes())]);
        let read = read(&deck, "Break.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert_eq!(words_on(&read.slides[0]), ["First & last\nUnder it", "John 3:16\nFor God"]);
        assert_eq!(
            read.check[0].1,
            ["a diagram's points came in as boxes, not in its own form", "some words couldn't come in"]
        );
    }

    #[test]
    fn a_picture_that_fills_a_shape_keeps_its_place_and_faintness_and_the_shape_its_outline() {
        let filled = |link: &str, inside: &str, more: &str| {
            let fill = format!(
                "<a:prstGeom prst=\"rect\"/><a:blipFill><a:blip r:embed=\"{link}\">{inside}</a:blip>{more}</a:blipFill>\
                 <a:ln w=\"25400\"><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill></a:ln>"
            );
            text_shape("P", "", &(xfrm(0, 0, 1000000, 1000000) + &fill), "<a:p/>")
        };
        let shapes =
            filled(
                "rId2",
                "<a:alphaModFix amt=\"15000\"/>",
                "<a:stretch><a:fillRect l=\"-25000\" r=\"-25000\"/></a:stretch>",
            ) + &filled("rId2", "", "<a:srcRect l=\"50000\"/><a:stretch><a:fillRect t=\"-100000\"/></a:stretch>")
                + &filled("rId2", "", "<a:tile/>")
                + &filled("rId3", "", "");
        let links = vec![("rId2", "image", "../media/image1.png"), ("rId3", "image", "../media/a.svg")];
        let deck = frame(
            &[(String::new(), slide("", "", &shapes), links)],
            vec![("ppt/media/image1.png".to_owned(), picture_bytes())],
        );
        let mut crops = Vec::new();
        let mut save = |_: &[u8], _: &str, crop: Option<[f32; 4]>| {
            crops.push(crop);
            Ok((format!("{}.png", crops.len()), 1))
        };
        let read = read(&deck, "Fill.pptx", 300, &mut save, &on).unwrap();
        let sixth = 0.25 / 1.5;
        for (crop, want) in crops.iter().zip([Some([sixth, 0.0, sixth, 0.0]), Some([0.5, 0.5, 0.0, 0.0]), None]) {
            let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.001);
            assert!(crop.zip(want).map_or(*crop == want, |(a, b)| near(a, b)), "{crop:?} {want:?}");
        }
        let [_, faint, solid, _, outline] = &read.slides[0].objects[..] else { panic!("{:?}", read.slides[0].objects) };
        assert_eq!((faint.opacity, solid.opacity), (0.15, 1.0));
        assert!(matches!(outline.kind, ObjectKind::Shape { .. }) && outline.stroke.is_some(), "{outline:?}");
        assert_eq!(read.check[0].1, ["a picture couldn't be read"]);
    }

    #[test]
    fn a_faded_background_picture_lies_on_white() {
        // One that hides all of the slide has nothing behind it.
        for (fading, behind) in [("<a:alphaModFix amt=\"35000\"/>", 1), ("<a:alphaModFix/>", 0), ("", 0)] {
            let bg = format!(
                "<p:bg><p:bgPr><a:blipFill><a:blip r:embed=\"rId2\">{fading}</a:blip><a:stretch/></a:blipFill></p:bgPr></p:bg>"
            );
            let deck = frame(
                &[(String::new(), slide("", &bg, ""), vec![("rId2", "image", "../media/image1.jpg")])],
                vec![("ppt/media/image1.jpg".to_owned(), b"\xff\xd8\xff only its first bytes".to_vec())],
            );
            let mut save = |_: &[u8], _: &str, _: Option<[f32; 4]>| Ok(("1.png".to_owned(), 1));
            let read = super::read(&deck, "Faded.pptx", 300, &mut save, &on).unwrap();
            let objects = &read.slides[0].objects;
            assert_eq!(objects.len(), behind + 1, "{fading}: {objects:?}");
            assert!(behind == 0 || objects[0].fill == Some(Rgba::WHITE), "{objects:?}");
        }
        // So do colours that let light through, and none at all.
        let colour = |alpha: &str| format!("<a:srgbClr val=\"102030\">{alpha}</a:srgbClr>");
        let (clear, full) = (colour("<a:alpha val=\"40000\"/>"), colour(""));
        let gradient = |last: &str| {
            format!(
                "<a:gradFill><a:gsLst><a:gs pos=\"0\">{full}</a:gs><a:gs pos=\"100000\">{last}</a:gs></a:gsLst><a:lin ang=\"0\"/></a:gradFill>"
            )
        };
        let pattern = |back: &str| {
            format!("<a:pattFill prst=\"pct50\"><a:fgClr>{full}</a:fgClr><a:bgClr>{back}</a:bgClr></a:pattFill>")
        };
        let (white, own) = (Some(Rgba::WHITE), Some(Rgba::rgb(16, 32, 48)));
        for (fill, first, all) in [
            (format!("<a:solidFill>{clear}</a:solidFill>"), Some(Rgba::rgb(159, 166, 172)), 1),
            (format!("<a:solidFill>{full}</a:solidFill>"), own, 1),
            (gradient(&clear), white, 2),
            (gradient(&full), own, 1),
            (pattern(&clear), white, 2),
            (pattern(&full), None, 1),
            ("<a:noFill/>".to_owned(), white, 1),
        ] {
            let bg = format!("<p:bg><p:bgPr>{fill}</p:bgPr></p:bg>");
            let deck = frame(&[(String::new(), slide("", &bg, ""), Vec::new())], Vec::new());
            let mut save = |_: &[u8], _: &str, _: Option<[f32; 4]>| Ok(("1.png".to_owned(), 1));
            let read = super::read(&deck, "Clear.pptx", 300, &mut save, &on).unwrap();
            let objects = &read.slides[0].objects;
            assert_eq!(objects.len(), all, "{fill}: {objects:?}");
            assert_eq!(objects[0].fill, first, "{fill}: {objects:?}");
        }
    }

    #[test]
    fn a_picture_that_fills_part_of_its_box_leaves_the_rest_clear() {
        let crop = |inside: &str| {
            let xml = format!("<blipFill>{inside}</blipFill>");
            crop_of(parse(&xml).unwrap().root_element())
        };
        let is = |inside: &str, want: Option<[f32; 4]>| {
            let found = crop(inside);
            let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.001);
            assert!(found.zip(want).map_or(found == want, |(a, b)| near(a, b)), "{inside}: {found:?}, not {want:?}");
        };
        // Said by the one or the other: a picture in the middle half of its box.
        is("<srcRect l=\"-50000\" r=\"-50000\"/>", Some([-0.5, 0.0, -0.5, 0.0]));
        is("<stretch><fillRect l=\"25000\" r=\"25000\"/></stretch>", Some([-0.5, 0.0, -0.5, 0.0]));
        // Cut above, with room below it.
        is("<srcRect t=\"20000\" b=\"-40000\"/>", Some([0.0, 0.2, 0.0, -0.4]));
        // A slip of a hair is none, nor is a box with no picture left in it.
        is("<srcRect l=\"-200\" t=\"-1\"/>", None);
        is("<stretch><fillRect l=\"60000\" r=\"60000\"/></stretch>", None);
        is("<srcRect l=\"60000\" r=\"50000\"/>", None);
        // Cut at a side and drawn in from it: what was cut doesn't show there.
        is("<srcRect l=\"20000\"/><stretch><fillRect l=\"25000\"/></stretch>", Some([0.2, 0.0, 0.0, 0.0]));

        // On the slide: the box keeps its size and its line, a colour behind shows in the room, and
        // beside a background it is white.
        let pic = format!(
            "<p:pic><p:nvPicPr><p:cNvPr id=\"4\" name=\"Logo\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>\
             <p:blipFill><a:blip r:embed=\"rId2\"/><a:srcRect l=\"-50000\" r=\"-50000\"/></p:blipFill>\
             <p:spPr>{}<a:prstGeom prst=\"rect\"/><a:solidFill><a:srgbClr val=\"00FF00\"/></a:solidFill>\
             <a:ln w=\"25400\"><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill></a:ln></p:spPr></p:pic>",
            xfrm(1_000_000, 1_000_000, 3_000_000, 1_000_000)
        );
        let bg = "<p:bg><p:bgPr><a:blipFill><a:blip r:embed=\"rId2\"/><a:stretch><a:fillRect t=\"50000\"/></a:stretch></a:blipFill></p:bgPr></p:bg>";
        let links = vec![("rId2", "image", "../media/image1.jpg")];
        let deck = frame(
            &[(String::new(), slide("", bg, &pic), links)],
            vec![("ppt/media/image1.jpg".to_owned(), b"\xff\xd8\xff only its first bytes are looked at".to_vec())],
        );
        let mut crops = Vec::new();
        let mut save = |_: &[u8], _: &str, crop: Option<[f32; 4]>| {
            crops.push(crop);
            Ok((format!("{}.png", crops.len()), 1))
        };
        let read = read(&deck, "Room.pptx", 300, &mut save, &on).unwrap();
        assert_eq!(crops, [Some([0.0, -1.0, 0.0, 0.0]), Some([-0.5, 0.0, -0.5, 0.0])]);
        let [white, _, logo] = &read.slides[0].objects[..] else { panic!("{:?}", read.slides[0].objects) };
        assert_eq!(white.fill, Some(Rgba::WHITE));
        let place = logo.frame.unwrap();
        assert!((place.w / place.h - 3.0).abs() < 0.01, "{place:?}");
        assert!(logo.stroke.is_some() && logo.fill.is_some(), "{logo:?}");
    }

    #[test]
    fn a_diagrams_colours_are_turned_around_the_wheel() {
        let theme = Theme::default();
        let colours = Colours { theme: &theme, map: &HashMap::new(), placeholder: None };
        let of = |changes: &str| {
            let xml = format!("<srgbClr val=\"FF0000\">{changes}</srgbClr>");
            colours.of(parse(&xml).unwrap().root_element())
        };
        assert_eq!(of("<hueOff val=\"7200000\"/>"), Some(Rgba::rgb(0, 255, 0)));
        assert_eq!(of("<hueOff val=\"-7200000\"/>"), Some(Rgba::rgb(0, 0, 255)));
        assert_eq!(of("<satOff val=\"-100000\"/>"), Some(Rgba::rgb(128, 128, 128)));
        assert_eq!(of("<hueOff val=\"0\"/><satOff val=\"0\"/><lumOff val=\"0\"/>"), Some(Rgba::rgb(255, 0, 0)));
    }

    #[test]
    fn a_strict_file_and_one_in_wide_letters_or_other_capitals_are_read() {
        let place = xfrm(914400, 914400, 1828800, 914400);
        let shape = text_shape("T", "", &place, "<a:p><a:r><a:t>Grace</a:t></a:r></a:p>");
        let plain = one_slide(&shape);
        let whole = read(&plain, "Plain.pptx", 300, &mut numbered_saver(), &on).unwrap();
        let same = |deck: &[u8], what: &str| {
            let read = read(deck, "Other.pptx", 300, &mut numbered_saver(), &on).unwrap();
            assert_eq!(read.check, [], "{what}");
            assert_eq!(words_on(&read.slides[0]), ["Grace"], "{what}");
            assert_eq!(read.slides[0].objects[1].frame, whole.slides[0].objects[1].frame, "{what}");
        };
        let texts = || unzip_all(&plain).into_iter().map(|(name, bytes)| (name, String::from_utf8(bytes).unwrap()));
        // Strict: other names for the kinds of links and things, and lengths with their unit.
        let strict = texts().map(|(name, xml)| {
            let xml = xml.replace(REL, R_NS_STRICT).replace("x=\"914400\" y=\"914400\"", "x=\"1in\" y=\"72pt\"");
            (name, xml.into_bytes())
        });
        same(&zipped(&strict.collect::<Vec<_>>()), "strict");
        let wide = texts().map(|(name, xml)| match name.as_str() {
            "ppt/slides/slide1.xml" => {
                (name, "\u{feff}".encode_utf16().chain(xml.encode_utf16()).flat_map(u16::to_be_bytes).collect())
            }
            _ => (name, xml.into_bytes()),
        });
        same(&zipped(&wide.collect::<Vec<_>>()), "wide letters");
        let capitals = texts().map(|(name, xml)| (name.replace("slides/slide1", "Slides/Slide1"), xml.into_bytes()));
        same(&zipped(&capitals.collect::<Vec<_>>()), "other capitals");
        // A share as a share: half of black's and white's way.
        let xml = "<srgbClr val=\"FFFFFF\"><lumMod val=\"50%\"/></srgbClr>";
        assert_eq!(num(parse(xml).unwrap().root_element().first_element_child().unwrap(), "val"), Some(50_000.0));
    }

    #[test]
    fn a_file_with_a_password_is_named_as_that() {
        let mut locked = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        let refused = |bytes: &[u8]| read(bytes, "Locked.pptx", 300, &mut numbered_saver(), &on).unwrap_err();
        assert_eq!(refused(&locked), "Locked.pptx isn't a .pptx file (it isn't a zip).");
        locked.extend("EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(refused(&locked), "Locked.pptx has a password. Save a copy without one, then import that.");
    }

    #[test]
    fn letters_keep_their_room_their_shadow_their_line_and_their_gradient() {
        let shadow = "<a:effectLst><a:outerShdw blurRad=\"63500\" dist=\"25400\" dir=\"2700000\"><a:srgbClr val=\"112233\"><a:alpha val=\"40000\"/></a:srgbClr></a:outerShdw></a:effectLst>";
        let look = format!(
            "<a:rPr sz=\"2000\" spc=\"300\" cap=\"small\"><a:ln w=\"12700\"><a:solidFill><a:srgbClr val=\"00FF00\"/></a:solidFill></a:ln>\
             <a:gradFill><a:gsLst><a:gs pos=\"0\"><a:srgbClr val=\"FF0000\"/></a:gs><a:gs pos=\"100000\"><a:srgbClr val=\"0000FF\"/></a:gs></a:gsLst><a:lin ang=\"0\"/></a:gradFill>{shadow}</a:rPr>"
        );
        let place = xfrm(0, 0, 4000000, 800000);
        let rich = text_shape("T", "", &place, &format!("<a:p><a:r>{look}<a:t>Glory</a:t></a:r></a:p>"));
        let plain = text_shape("T", "", &place, "<a:p><a:r><a:t>Glory</a:t></a:r></a:p>");
        // A shadow on a box of no fill is its words' own; on a filled one it is the box's.
        let of_box = text_shape("T", "", &(place.clone() + shadow), "<a:p><a:r><a:t>Glory</a:t></a:r></a:p>");
        let fill = "<a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill>";
        let filled = text_shape("T", "", &(place + fill + shadow), "<a:p><a:r><a:t>Glory</a:t></a:r></a:p>");
        let deck = one_slide(&(rich + &plain + &of_box + &filled));
        let read = read(&deck, "Look.pptx", 300, &mut numbered_saver(), &on).unwrap();
        let [_, rich, plain, of_box, filled, on_it] = &read.slides[0].objects[..] else {
            panic!("{:?}", read.slides[0].objects)
        };
        let point = 1920.0 / 9_144_000.0 * 12_700.0;
        let near = |a: Option<f32>, points: f32| (a.unwrap() - points * point as f32).abs() < 0.01;
        let style = text_of(rich).1;
        assert!(near(style.letter_spacing, 3.0) && near(style.outline_width, 0.5), "{style:?}");
        assert_eq!((style.outline_color, style.caps), (Some(Rgba::rgb(0, 255, 0)), Some(Caps::None)));
        assert_eq!(
            (style.fill, style.gradient.as_ref().unwrap().to),
            (Some(Rgba::rgb(255, 0, 0)), Rgba::rgb(0, 0, 255))
        );
        let cast = style.shadow_look.unwrap();
        assert_eq!(
            (style.shadow, cast.color, cast.angle),
            (Some(true), Rgba::rgb(0x11, 0x22, 0x33), 315.0),
            "down and right"
        );
        assert!(near(Some(cast.offset), 2.0) && near(Some(cast.blur), 5.0) && (cast.opacity - 0.4).abs() < 0.01);
        let style = text_of(plain).1;
        assert_eq!((style.shadow, style.letter_spacing, style.outline_width), (Some(false), Some(0.0), Some(0.0)));
        assert_eq!((text_of(of_box).1.shadow_look, of_box.shadow), (Some(cast), None));
        assert_eq!((text_of(on_it).1.shadow, on_it.shadow, filled.shadow), (Some(false), None, Some(cast)));
    }

    /// The one shape of a slide, with a shadow down and to the right that says `more` of itself.
    fn cast_by(attrs: &str, look: &str, more: &str) -> Vec<Object> {
        let cast = format!(
            "<a:effectLst><a:outerShdw dist=\"25400\" dir=\"2700000\" {more}><a:srgbClr val=\"000000\"/></a:outerShdw></a:effectLst>"
        );
        let place = xfrm(0, 0, 2000000, 1000000).replace("<a:xfrm>", &format!("<a:xfrm{attrs}>"));
        let shape = format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"S\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{place}<a:prstGeom prst=\"rect\"/>{look}{cast}</p:spPr></p:sp>"
        );
        let mut read = read(&one_slide(&shape), "S.pptx", 300, &mut numbered_saver(), &on).unwrap();
        read.slides.remove(0).objects.split_off(1)
    }

    pub(super) const RED_FILL: &str = "<a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill>";

    #[test]
    fn only_what_is_filled_casts_a_shadow_and_no_stronger_than_it_is_solid() {
        let line = "<a:ln w=\"25400\"><a:solidFill><a:srgbClr val=\"0000FF\"/></a:solidFill></a:ln>";
        let hollow = cast_by("", &format!("<a:noFill/>{line}"), "");
        assert!(hollow[0].stroke.is_some() && hollow[0].shadow.is_none(), "it would fill the box with dark");
        let of = |alpha: &str| {
            RED_FILL.replace("/></a:solidFill>", &format!("><a:alpha val=\"{alpha}\"/></a:srgbClr></a:solidFill>"))
        };
        let strength = |alpha: &str| cast_by("", &of(alpha), "")[0].shadow.map(|cast| cast.opacity);
        assert!((strength("100000").unwrap() - 1.0).abs() < 0.01 && (strength("50000").unwrap() - 0.5).abs() < 0.01);
        assert_eq!(strength("0"), None);
        assert!(cast_by("", RED_FILL, "sy=\"20000\" kx=\"1200000\"")[0].shadow.is_none(), "one along the floor");
    }

    #[test]
    fn a_picture_with_clear_parts_casts_no_shadow_and_a_solid_one_does() {
        let png = |colour: png::ColorType, data: &[u8], clear: Option<&[u8]>| {
            let mut out = Vec::new();
            let mut encoder = png::Encoder::new(&mut out, 2, 2);
            encoder.set_color(colour);
            encoder.set_depth(png::BitDepth::Eight);
            if let Some(clear) = clear {
                encoder.set_trns(clear.to_vec());
            }
            encoder.write_header().unwrap().write_image_data(data).unwrap();
            out
        };
        let casts = |bytes: Vec<u8>| {
            let shadow =
                "<a:effectLst><a:outerShdw dist=\"25400\"><a:srgbClr val=\"000000\"/></a:outerShdw></a:effectLst>";
            let picture = format!(
                "<p:pic><p:nvPicPr><p:cNvPr id=\"6\" name=\"P\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId2\"/></p:blipFill><p:spPr>{}{shadow}</p:spPr></p:pic>",
                xfrm(0, 0, 1000000, 1000000)
            );
            let deck = frame(
                &[(String::new(), slide("", "", &picture), vec![("rId2", "image", "../media/image1.png")])],
                vec![("ppt/media/image1.png".to_owned(), bytes)],
            );
            let read = read(&deck, "P.pptx", 300, &mut numbered_saver(), &on).unwrap();
            read.slides[0].objects.iter().any(|object| object.shadow.is_some())
        };
        assert!(casts(png(png::ColorType::Rgb, &[200; 12], None)));
        assert!(!casts(png(png::ColorType::Rgba, &[200; 16], None)));
        assert!(!casts(png(png::ColorType::Rgb, &[200; 12], Some(&[0, 200, 0, 200, 0, 200]))), "one colour is clear");
        assert!(!has_no_clear_dots(b"\x89PNG\r\n\x1a\n") && has_no_clear_dots(b"\xff\xd8\xff"));
    }

    #[test]
    fn a_shadow_that_stays_falls_the_same_way_on_a_turned_shape() {
        let angle = |attrs: &str, more: &str| cast_by(attrs, RED_FILL, more)[0].shadow.unwrap().angle;
        let still = "rotWithShape=\"0\"";
        assert_eq!((angle("", still), angle(" rot=\"5400000\"", "")), (315.0, 315.0));
        // Turned a quarter to the right, ours is set a quarter to the left to fall as it did.
        assert_eq!(angle(" rot=\"5400000\"", still), 45.0);
        assert_eq!((angle(" flipH=\"1\"", still), angle(" flipV=\"1\"", still)), (225.0, 45.0));
        // Mirrored first and then turned: 180 less (315 and 90).
        assert_eq!(angle(" rot=\"5400000\" flipH=\"1\"", still), 135.0);
    }

    #[test]
    fn a_shadow_that_stays_does_so_in_a_mirrored_group_and_on_words_down_a_side() {
        let cast = "<a:effectLst><a:outerShdw dist=\"25400\" dir=\"2700000\" rotWithShape=\"0\"><a:srgbClr val=\"000000\"/></a:outerShdw></a:effectLst>";
        let look = format!("{}<a:prstGeom prst=\"rect\"/>{RED_FILL}{cast}", xfrm(0, 0, 1000000, 500000));
        let too_far = group("", "", &text_shape("Far", "", &look, "<a:p/>").replace("x=\"0\"", "x=\"1e11\""))
            .replace("<a:chExt cx=\"2000000\"", "<a:chExt cx=\"1\"");
        let turning = text_shape("Turning", "", &look.replace(" rotWithShape=\"0\"", ""), "<a:p/>");
        let plain = text_shape("Plain", "", &look, "<a:p/>");
        let down = text_shape("Down", "", &look, "<a:p><a:r><a:t>Down</a:t></a:r></a:p>");
        let down = down.replace("name=\"Down\"/><p:cNvSpPr/>", "name=\"Down\"/><p:cNvSpPr txBox=\"1\"/>");
        let down = down.replace("<a:bodyPr/>", "<a:bodyPr vert=\"vert\"/>");
        assert!(down.contains("txBox") && down.contains("vert="));
        let read = read(
            &one_slide(&group(" flipH=\"1\"", "", &(too_far + &turning + &plain + &down))),
            "G.pptx",
            300,
            &mut numbered_saver(),
            &on,
        )
        .unwrap();
        let [_, turning, plain, down] = &read.slides[0].objects[..] else { panic!("{:?}", read.slides[0].objects) };
        assert_eq!(turning.shadow.unwrap().angle, 315.0, "the mark of the one left out is gone with it");
        assert_eq!((plain.flip_h, plain.shadow.unwrap().angle), (true, 225.0));
        assert_eq!((down.rotation, down.shadow.unwrap().angle), (90.0, 45.0));
    }

    #[test]
    fn a_shape_has_the_typeface_its_style_names() {
        let face = |idx: &str, own: &str| {
            let shape = text_shape("T", "", &xfrm(0, 0, 4000000, 800000), "<a:p><a:r><a:t>Glory</a:t></a:r></a:p>");
            let style = format!("<p:style><a:fontRef idx=\"{idx}\"/></p:style><p:txBody>");
            let shape = shape.replace("<p:txBody>", &style).replace("<a:bodyPr/>", &format!("<a:bodyPr/>{own}"));
            let read = read(&one_slide(&shape), "F.pptx", 300, &mut numbered_saver(), &on).unwrap();
            text_of(&read.slides[0].objects[1]).1.font_family.clone()
        };
        assert_eq!((face("major", "").as_deref(), face("minor", "").as_deref()), (Some("Georgia"), Some("Verdana")));
        let own =
            "<a:lstStyle><a:lvl1pPr><a:defRPr><a:latin typeface=\"Courier\"/></a:defRPr></a:lvl1pPr></a:lstStyle>";
        assert_eq!(face("major", own).as_deref(), Some("Courier"));
        let second = own.replace("lvl1pPr", "lvl2pPr");
        assert_eq!(face("major", &second).as_deref(), Some("Georgia"), "only its second level names one");
        // The same with the colour.
        let own = "<a:lstStyle><a:lvl1pPr><a:defRPr><a:solidFill><a:srgbClr val=\"00FF00\"/></a:solidFill></a:defRPr></a:lvl1pPr></a:lstStyle>";
        let colour = |own: &str| {
            let shape = text_shape("T", "", &xfrm(0, 0, 4000000, 800000), "<a:p><a:r><a:t>Glory</a:t></a:r></a:p>");
            let style = "<p:style><a:fontRef idx=\"minor\"><a:srgbClr val=\"0000FF\"/></a:fontRef></p:style><p:txBody>";
            let shape = shape.replace("<p:txBody>", style).replace("<a:bodyPr/>", &format!("<a:bodyPr/>{own}"));
            let read = read(&one_slide(&shape), "F.pptx", 300, &mut numbered_saver(), &on).unwrap();
            text_of(&read.slides[0].objects[1]).1.fill.unwrap()
        };
        assert_eq!([colour("").b, colour(own).g, colour(own).b], [255, 255, 0]);
    }

    #[test]
    fn a_themes_spare_colours_are_not_its_own() {
        let scheme = |colour: &str| format!("<clrScheme><accent1><srgbClr val=\"{colour}\"/></accent1></clrScheme>");
        let spare = format!(
            "<extraClrSchemeLst><extraClrScheme>{}<clrMap/></extraClrScheme></extraClrSchemeLst>",
            scheme("000000")
        );
        let theme = format!("<theme><themeElements>{}</themeElements>{spare}</theme>", scheme("0066CC"));
        assert_eq!(read_theme(&parse(&theme).unwrap()).colors["accent1"], Rgba::rgb(0, 0x66, 0xCC));
    }

    #[test]
    fn a_shape_filled_with_the_background_has_the_part_of_it_that_is_behind() {
        let style = "<p:style><a:fillRef idx=\"1\"><a:srgbClr val=\"00FF00\"/></a:fillRef></p:style><p:txBody>";
        let placed = |bg: &str, own: &str, place: &str, group: Option<&str>| {
            let shape = text_shape("Half", "", &format!("{place}<a:prstGeom prst=\"rect\"/>{own}"), "<a:p/>");
            let shape = match group {
                Some(turns) => format!(
                    "<p:grpSp><p:nvGrpSpPr/><p:grpSpPr><a:xfrm {turns}><a:off x=\"0\" y=\"0\"/><a:ext cx=\"9144000\" cy=\"5143500\"/>\
                     <a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"9144000\" cy=\"5143500\"/></a:xfrm></p:grpSpPr>{shape}</p:grpSp>"
                ),
                None => shape,
            };
            let shape = shape.replace("<p:sp>", "<p:sp useBgFill=\"1\">").replace("<p:txBody>", style);
            let deck = one_slide(&shape);
            let mut parts = unzip_all(&deck);
            let slide = parts.iter_mut().find(|(name, _)| name == "ppt/slides/slide1.xml").unwrap();
            let written = String::from_utf8(slide.1.clone()).unwrap();
            assert!(written.contains("<p:spTree>"));
            let bg = format!("<p:bg><p:bgPr>{bg}<a:effectLst/></p:bgPr></p:bg><p:spTree>");
            slide.1 = written.replace("<p:spTree>", &bg).into_bytes();
            let read = read(&zipped(&parts), "B.pptx", 300, &mut numbered_saver(), &on).unwrap();
            let object = read.slides[0].objects.iter().find(|object| object.name == "Half").unwrap().clone();
            (object.fill.unwrap(), object.gradient)
        };
        // The lower half of the slide.
        let half = xfrm(0, 2571750, 9144000, 2571750);
        let filled = |bg: &str, own: &str| placed(bg, own, &half, None);
        assert_eq!(filled(RED_FILL, ""), (Rgba::rgb(255, 0, 0), None));
        let own = "<a:solidFill><a:srgbClr val=\"0000FF\"/></a:solidFill>";
        assert_eq!(filled(RED_FILL, own), (Rgba::rgb(0, 0, 255), None), "a fill of its own comes first");
        // (Of three colours, so mixed plainly.)
        let down = "<a:gradFill><a:gsLst><a:gs pos=\"0\"><a:srgbClr val=\"000000\"/></a:gs><a:gs pos=\"25000\"><a:srgbClr val=\"320000\"/></a:gs><a:gs pos=\"100000\"><a:srgbClr val=\"C80000\"/></a:gs></a:gsLst><a:lin ang=\"5400000\"/></a:gradFill>";
        let (from, gradient) = filled(down, "");
        assert_eq!((from, gradient.unwrap().to), (Rgba::rgb(100, 0, 0), Rgba::rgb(200, 0, 0)));
        // Turned or mirrored, by itself or with its group, it still has what is behind it: ours turns
        // and is mirrored with the object, so it starts from the other end or runs across.
        let ends = |place: &str, group: Option<&str>| {
            let (from, gradient) = placed(down, "", place, group);
            let gradient = gradient.unwrap();
            (from.r, gradient.to.r, gradient.angle.round())
        };
        let turned = |turns: &str| half.replace("<a:xfrm>", &format!("<a:xfrm {turns}>"));
        assert_eq!(ends(&half, None), (100, 200, 90.0));
        assert_eq!(ends(&turned("flipV=\"1\""), None), (100, 200, 270.0));
        assert_eq!(ends(&turned("flipH=\"1\""), None), (100, 200, 90.0));
        assert_eq!(ends(&turned("rot=\"10800000\""), None), (100, 200, 270.0));
        // A square in the middle, a fifth of the slide's height, turned to its side.
        let square = xfrm(4057650, 2057400, 1028700, 1028700);
        assert_eq!(ends(&square, None), (80, 120, 90.0));
        assert_eq!(ends(&square.replace("<a:xfrm>", "<a:xfrm rot=\"5400000\">"), None), (80, 120, 0.0));
        // The upper half in a group turned upside down stands below.
        let upper = xfrm(0, 0, 9144000, 2571750);
        assert_eq!(ends(&upper, None), (0, 100, 90.0));
        assert_eq!(ends(&upper, Some("flipV=\"1\"")), (100, 200, 270.0));
        assert_eq!(ends(&upper, Some("rot=\"10800000\"")), (100, 200, 270.0));
    }

    /// The picture of each is made of the dots behind it, and cut to the shape's own form.
    #[test]
    fn a_shape_filled_with_a_background_picture_has_the_part_of_it_that_is_behind() {
        // Each dot says where it is.
        let picture = |solid: bool| {
            let dots = image::RgbImage::from_fn(160, 90, |x, y| image::Rgb([x as u8, y as u8, 0]));
            let mut picture = std::io::Cursor::new(Vec::new());
            let dots = image::DynamicImage::from(dots);
            let dots = if solid { dots } else { dots.into_rgba8().into() };
            dots.write_to(&mut picture, image::ImageFormat::Png).unwrap();
            picture.into_inner()
        };
        let come = |xfrm: &str, form: &str, bg: &str, solid: bool| {
            let shape = text_shape("Part", "", &format!("{xfrm}<a:prstGeom prst=\"{form}\"/>"), "<a:p/>")
                .replace("<p:sp>", "<p:sp useBgFill=\"1\">");
            let bg = format!("<p:bg><p:bgPr><a:blipFill><a:blip r:embed=\"rId2\"/>{bg}</a:blipFill></p:bgPr></p:bg>");
            let links = vec![("rId2", "image", "../media/image1.png")];
            let deck = frame(
                &[(String::new(), slide("", &bg, &shape), links)],
                vec![("ppt/media/image1.png".to_owned(), picture(solid))],
            );
            let mut made = Vec::new();
            let mut save = |bytes: &[u8], _: &str, _: Option<[f32; 4]>| {
                made.push(image::load_from_memory(bytes).unwrap().into_rgb8());
                Ok((format!("{}.png", made.len()), 1))
            };
            let read = read(&deck, "Part.pptx", 300, &mut save, &on).unwrap();
            let part = read.slides[0].objects.iter().find(|object| object.name == "Part").map(|o| o.kind.clone());
            let ends = made.get(1).map(|made| {
                let (w, h) = made.dimensions();
                let ends = [made.get_pixel(0, 0).0, made.get_pixel(w - 1, h - 1).0];
                ((w, h), ends.map(|dot| [dot[0], dot[1]]))
            });
            (ends, part, read.check.len())
        };
        // A box a quarter in from each side of the slide.
        let place = xfrm(2_286_000, 1_285_875, 4_572_000, 2_571_750);
        let whole = "<a:stretch><a:fillRect/></a:stretch>";
        let near = |ends: Option<(_, [[u8; 2]; 2])>, want: [[u8; 2]; 2]| {
            let (size, ends) = ends.unwrap();
            assert_eq!(size, (960, 540));
            let all = ends.iter().flatten().zip(want.iter().flatten());
            assert!(all.clone().all(|(a, b)| a.abs_diff(*b) <= 1), "{ends:?} {want:?}");
        };
        let (ends, kind, marks) = come(&place, "roundRect", whole, true);
        near(ends, [[40, 22], [119, 67]]);
        assert_eq!((kind.unwrap().image_mask().unwrap().0, marks), (ImageMask::Rounded, 0));
        // Of a background that shows only the right half of its picture.
        let half = format!("<a:srcRect l=\"50000\"/>{whole}");
        near(come(&place, "rect", &half, true).0, [[100, 22], [139, 67]]);
        // Cut to the dot the background itself is cut to: 53.76 of 160 is 53.
        let third = format!("<a:srcRect l=\"33600\"/>{whole}");
        let left = come(&xfrm(0, 0, 4_572_000, 2_571_750), "rect", &third, true).0.unwrap();
        assert_eq!(left.1[0], [53, 0]);
        // What we can't have right is marked, as before.
        let turned = place.replace("<a:xfrm>", "<a:xfrm rot=\"5400000\">");
        let mirrored = place.replace("<a:xfrm>", "<a:xfrm flipH=\"1\">");
        assert!(turned != place && mirrored != place);
        for (place, solid) in [(&turned, true), (&mirrored, true), (&place, false)] {
            let (ends, _, marks) = come(place, "rect", whole, solid);
            assert_eq!((ends, marks), (None, 1));
        }
    }

    /// A diagram's shapes are in a part of their own, and turn with the slide's group round the diagram.
    #[test]
    fn a_diagram_in_a_turned_group_has_no_part_of_the_background_picture() {
        let name = "ppt/slides/slide1.xml";
        let place = "<a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"2000000\" cy=\"1000000\"/></a:xfrm>";
        let shape =
            drawn(place, "<a:prstGeom prst=\"rect\"/>", "Word", "").replace("<dsp:sp>", "<dsp:sp useBgFill=\"1\">");
        let mut picture = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(160, 90).write_to(&mut picture, image::ImageFormat::Png).unwrap();
        let parts = vec![
            diagram_data(1, "rIdS1"),
            drawing(1, &shape),
            ("ppt/media/image1.png".to_owned(), picture.into_inner()),
        ];
        let deck = diagram_deck(1, parts);
        let text =
            |at: &str| String::from_utf8(unzip_all(&deck).into_iter().find(|(n, _)| n == at).unwrap().1).unwrap();
        let rels = "ppt/slides/_rels/slide1.xml.rels";
        let link =
            format!("<Relationship Id=\"rIdB\" Type=\"{REL}/image\" Target=\"../media/image1.png\"/></Relationships>");
        let deck = with_part(&deck, rels, &text(rels).replace("</Relationships>", &link));
        let bg = "<p:cSld><p:bg><p:bgPr><a:blipFill><a:blip r:embed=\"rIdB\"/><a:stretch><a:fillRect/></a:stretch></a:blipFill></p:bgPr></p:bg>";
        let slide = text(name).replacen("<p:cSld>", bg, 1);
        assert!(slide.contains("rIdB"));
        // How many pictures are on the slide (its background is one), and what is marked.
        let come = |turn: &str| {
            let at = "<a:off x=\"1000000\" y=\"500000\"/><a:ext cx=\"4000000\" cy=\"2000000\"/>\
                      <a:chOff x=\"1000000\" y=\"500000\"/><a:chExt cx=\"4000000\" cy=\"2000000\"/>";
            let group =
                format!("<p:grpSp><p:nvGrpSpPr/><p:grpSpPr><a:xfrm {turn}>{at}</a:xfrm></p:grpSpPr><p:graphicFrame>");
            let slide = slide.replacen("<p:graphicFrame>", &group, 1);
            let slide = slide.replacen("</p:graphicFrame>", "</p:graphicFrame></p:grpSp>", 1);
            let read = read(&with_part(&deck, name, &slide), "Plan.pptx", 300, &mut numbered_saver(), &on).unwrap();
            let pictures = read.slides[0].objects.iter().filter(|o| matches!(o.kind, ObjectKind::Image { .. }));
            let missing = read.check.iter().flat_map(|(_, why)| why).any(|why| why == "a shape couldn't be drawn");
            (pictures.count(), missing)
        };
        assert_eq!(come(""), (2, false));
        assert_eq!([come("rot=\"5400000\""), come("flipH=\"1\"")], [(1, true); 2]);
    }

    /// A shape with this fill, first on its slide.
    fn filled_with(fill: &str) -> Object {
        let shape = text_shape(
            "Filled",
            "",
            &format!("{}<a:prstGeom prst=\"rect\"/>{fill}", xfrm(0, 0, 2000000, 1000000)),
            "<a:p/>",
        );
        let read = read(&one_slide(&shape), "F.pptx", 300, &mut numbered_saver(), &on).unwrap();
        read.slides[0].objects.iter().find(|object| object.name == "Filled").unwrap().clone()
    }

    /// The colours of a gradient, each with its place and how solid it is.
    fn stops_of(stops: &[(u32, &str)]) -> String {
        let one = |(at, colour): &(u32, &str)| {
            let (colour, solid) = colour.split_once(' ').unwrap_or((colour, "100000"));
            format!("<a:gs pos=\"{at}\"><a:srgbClr val=\"{colour}\"><a:alpha val=\"{solid}\"/></a:srgbClr></a:gs>")
        };
        format!("<a:gsLst>{}</a:gsLst>", stops.iter().map(one).collect::<String>())
    }

    #[test]
    fn a_gradient_keeps_each_colour_its_place_and_where_it_runs_from() {
        let stops = stops_of(&[(100_000, "0000FF"), (0, "FF0000"), (30_000, "00FF00 50000")]);
        let line = filled_with(&format!("<a:gradFill>{stops}<a:lin ang=\"2700000\" scaled=\"1\"/></a:gradFill>"));
        let gradient = line.gradient.unwrap();
        assert_eq!((line.fill, gradient.to), (Some(Rgba::rgb(255, 0, 0)), Rgba::rgb(0, 0, 255)));
        let middle = sp_model::GradientStop { at: 0.3, color: Rgba { r: 0, g: 255, b: 0, a: 128 } };
        assert_eq!(gradient.stops.to_vec(), [middle]);
        assert_eq!((gradient.kind, &gradient.path), (GradientKind::Linear, &None));
        // (The box is twice as wide as high.)
        assert!((gradient.angle - 63.435).abs() < 0.01, "{}", gradient.angle);

        let path = |path: &str| {
            let object = filled_with(&format!("<a:gradFill>{stops}{path}</a:gradFill>"));
            let gradient = object.gradient.unwrap();
            assert_eq!((gradient.kind, gradient.stops.len()), (GradientKind::Radial, 1));
            (gradient.path.as_ref().unwrap().form, gradient.path.unwrap().from)
        };
        use sp_model::GradientForm::{Circle, Rectangle};
        let above =
            "<a:path path=\"circle\"><a:fillToRect l=\"50000\" t=\"-80000\" r=\"50000\" b=\"180000\"/></a:path>";
        assert_eq!(path(above), (Circle, [0.5, -0.8, 0.5, -0.8]));
        let middle = "<a:path path=\"rect\"><a:fillToRect l=\"20000\" t=\"50000\" r=\"20000\" b=\"50000\"/></a:path>";
        assert_eq!(path(middle), (Rectangle, [0.2, 0.5, 0.8, 0.5]));
        assert_eq!(path("<a:path path=\"shape\"/>"), (Rectangle, [0.5; 4]));
        // One colour all along is no gradient, however often it is said.
        let same = stops_of(&[(0, "FF0000"), (50_000, "FF0000"), (100_000, "FF0000")]);
        let plain = filled_with(&format!("<a:gradFill>{same}</a:gradFill>"));
        assert_eq!((plain.fill, plain.gradient), (Some(Rgba::rgb(255, 0, 0)), None));
        // The ends alike, another between them.
        let ends = stops_of(&[(0, "FF0000"), (50_000, "FFFFFF"), (100_000, "FF0000")]);
        assert_eq!(filled_with(&format!("<a:gradFill>{ends}</a:gradFill>")).gradient.unwrap().stops.len(), 1);
        // Two colours, or one there and back, run smoothly.
        let smooth = |stops: &[(u32, &str)]| {
            filled_with(&format!("<a:gradFill>{}</a:gradFill>", stops_of(stops))).gradient.unwrap().smooth
        };
        assert!(smooth(&[(0, "FF0000"), (100_000, "0000FF")]));
        assert!(smooth(&[(0, "FF0000"), (50_000, "FFFFFF"), (100_000, "FF0000")]));
        assert!(!smooth(&[(0, "FF0000"), (50_000, "FFFFFF"), (100_000, "0000FF")]));
    }

    #[test]
    fn a_line_round_a_shape_is_dashed_joined_and_coloured_as_the_file_says() {
        let look =
            |inside: &str| *filled_with(&format!("{RED_FILL}<a:ln w=\"76200\"{inside}</a:ln>")).line_look.unwrap();
        let red = "<a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill>";
        let dashed = look(&format!(
            " cap=\"rnd\">{red}<a:prstDash val=\"sysDot\"/><a:miter lim=\"800000\"/><a:tailEnd type=\"triangle\"/>"
        ));
        assert_eq!(
            (dashed.cap, dashed.join, &dashed.end),
            (sp_model::LineCap::Round, sp_model::LineJoin::Miter, &None)
        );
        assert!(
            (dashed.dashes[0] - 0.01).abs() < 1e-3 && (dashed.dashes[1] - 1.99).abs() < 1e-3,
            "{:?}",
            dashed.dashes
        );
        let runs = look(&format!(
            ">{}",
            format_args!("<a:gradFill>{}</a:gradFill>", stops_of(&[(0, "00FF00"), (100_000, "0000FF")]))
        ));
        assert_eq!(runs.gradient.unwrap().to, Rgba::rgb(0, 0, 255));
        // A line as usual has none.
        assert_eq!(filled_with(&format!("<a:ln w=\"76200\">{red}<a:round/></a:ln>")).line_look, None);
    }

    /// The colours of a gradient lie across the box a line is drawn over: from its left to its right,
    /// whichever end the line starts at.
    #[test]
    fn a_line_has_the_part_of_its_gradient_it_runs_through() {
        let run = |turns: &str, cy: i64, angle: usize, more: &str| {
            let stops = stops_of(&[(0, "000000"), (100_000, "C8C8C8")]);
            let place = xfrm(0, 1000000, 4000000, cy).replace("<a:xfrm>", &format!("<a:xfrm {turns}>"));
            let line = format!(
                "<p:cxnSp><p:nvCxnSpPr><p:cNvPr id=\"3\" name=\"L\"/></p:nvCxnSpPr><p:spPr>{place}<a:prstGeom prst=\"line\"/><a:ln w=\"25400\"><a:gradFill>{stops}<a:lin ang=\"{angle}\"/></a:gradFill>{more}</a:ln></p:spPr></p:cxnSp>"
            );
            let read = read(&one_slide(&line), "L.pptx", 300, &mut numbered_saver(), &on).unwrap();
            let line = read.slides[0].objects.iter().find(|object| object.name == "L").unwrap().clone();
            let (from, gradient) = match line.outline.as_ref().and_then(|outline| outline.look()) {
                Some(look) => (line.stroke.unwrap().color, look.gradient.clone()),
                None => (line.fill.unwrap(), line.gradient),
            };
            // Where the colour is darkest: at the line's start, or its end.
            gradient.map(|gradient| (from.r, gradient.to.r, line.rotation.round()))
        };
        for more in ["", "<a:prstDash val=\"dash\"/>"] {
            let (from, to, turn) = run("", 0, 0, more).unwrap();
            assert!(from < 3 && to > 197 && turn == 0.0, "{from} {to} {turn}");
            let (from, to, turn) = run("flipH=\"1\"", 0, 0, more).unwrap();
            assert!(from < 3 && to > 197 && turn == 180.0, "mirrored: {from} {to} {turn}");
            let (from, to, turn) = run("", 4000000, 5400000, more).unwrap();
            assert!(from < 3 && to > 197 && turn == 45.0, "slanted: {from} {to} {turn}");
        }
        // Across a level line it is no wider than the line: with dashes, one colour.
        assert_eq!(run("", 0, 5400000, "<a:prstDash val=\"dash\"/>"), None);
    }

    #[test]
    fn a_groups_gradient_runs_over_all_of_the_group() {
        let stops = stops_of(&[(0, "000000"), (50_000, "646464"), (100_000, "C8C8C8")]);
        let fill = format!("<a:gradFill>{stops}<a:lin ang=\"0\"/></a:gradFill>");
        let shape = |name: &str, x: i64| {
            text_shape(
                name,
                "",
                &format!("{}<a:prstGeom prst=\"rect\"/><a:grpFill/>", xfrm(x, 0, 1000000, 1000000)),
                "<a:p/>",
            )
        };
        let place = "<a:off x=\"0\" y=\"0\"/><a:ext cx=\"4000000\" cy=\"1000000\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"4000000\" cy=\"1000000\"/>";
        let group = format!(
            "<p:grpSp><p:nvGrpSpPr/><p:grpSpPr><a:xfrm>{place}</a:xfrm>{fill}</p:grpSpPr>{}{}</p:grpSp>",
            shape("First", 0),
            shape("Last", 3000000)
        );
        let read = read(&one_slide(&group), "G.pptx", 300, &mut numbered_saver(), &on).unwrap();
        let ends = |name: &str| {
            let object = read.slides[0].objects.iter().find(|object| object.name == name).unwrap();
            (object.fill.unwrap().r, object.gradient.as_ref().unwrap().to.r)
        };
        assert_eq!((ends("First"), ends("Last")), ((0, 50), (150, 200)));
    }

    /// A part of a gradient that runs out from a place runs out from the same place on the slide.
    #[test]
    fn a_part_of_a_round_gradient_runs_from_the_same_place() {
        let whole = SlideRect { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 };
        let round = |form| {
            let path = sp_model::GradientPath::new(form, [0.5; 4], [0.0, 0.0, 1.0, 1.0]).map(Box::new);
            Gradient { kind: GradientKind::Radial, to: Rgba::WHITE, path, ..Gradient::default() }
        };
        let seen = |form, turn: f32, flip: bool| {
            let mut object = base_object("Part", SlideRect { x: 960.0, y: 540.0, w: 200.0, h: 100.0 });
            (object.rotation, object.flip_h) = (turn, flip);
            let frame = object.frame.unwrap();
            let Fill::Gradient(_, part) = fills::part_of(Rgba::BLACK, &round(form), whole, &object, frame) else {
                panic!("no gradient");
            };
            let path = *part.path.unwrap();
            [path.from, path.to].map(|sides| sides.map(|side| (side * 100.0).round() / 100.0))
        };
        use sp_model::GradientForm::{Circle, Rectangle};
        assert_eq!(seen(Rectangle, 0.0, false), [[0.0; 4], [-4.8, -5.4, 4.8, 5.4]]);
        assert_eq!(seen(Rectangle, 0.0, true), [[1.0, 0.0, 1.0, 0.0], [-3.8, -5.4, 5.8, 5.4]]);
        // Turned a quarter, the slide's left is the object's lower side.
        assert_eq!(seen(Rectangle, 90.0, false)[0], [0.25, 1.5, 0.25, 1.5]);
        // One a hair high has the colour there, not the whole gradient: halfway to the right edge.
        for (form, share) in [(Rectangle, 0.5), (Circle, 480.0 / 960.0_f32.hypot(540.0))] {
            let object = base_object("Hair", SlideRect { x: 1340.0, y: 539.95, w: 200.0, h: 0.1 });
            let there = fills::part_of(Rgba::BLACK, &round(form), whole, &object, object.frame.unwrap());
            let Fill::Solid(colour) = there else { panic!("a gradient") };
            assert_eq!(colour.r, (255.0 * share).round() as u8);
        }
        let [from, to] = seen(Circle, 0.0, false);
        let reach = ((to[2] - from[2]) * 200.0).hypot((to[3] - from[3]) * 100.0);
        assert_eq!((from, reach.round()), ([0.0; 4], 960.0_f32.hypot(540.0).round()));
    }

    #[test]
    fn words_in_a_shape_filled_with_a_picture_behind_it_do_not_cast_its_shadow() {
        let casts = |filled: &str| {
            let deck = sample();
            let slide = unzip_all(&deck).into_iter().find(|(name, _)| name == "ppt/slides/slide2.xml").unwrap().1;
            let slide = String::from_utf8(slide).unwrap();
            let end = "cx=\"3000000\" cy=\"800000\"/></a:xfrm>";
            assert!(slide.contains(end) && slide.contains("<p:sp>"));
            let shadow =
                "<a:effectLst><a:outerShdw dist=\"25400\"><a:srgbClr val=\"000000\"/></a:outerShdw></a:effectLst>";
            let slide = slide.replacen("<p:sp>", filled, 1).replace(end, &format!("{end}{shadow}"));
            let deck = with_part(&deck, "ppt/slides/slide2.xml", &slide);
            let read = read(&deck, "Sample.pptx", 300, &mut numbered_saver(), &on).unwrap();
            let of = &read.slides[1].objects;
            let words = of.iter().find(|object| matches!(object.kind, ObjectKind::Text { .. })).unwrap();
            let marked = read.check.iter().any(|(n, _)| *n == 2);
            (words.shadow.is_some() || text_of(words).1.shadow == Some(true), marked)
        };
        assert_eq!(casts("<p:sp>"), (true, false), "without a fill the words cast it");
        assert_eq!(casts("<p:sp useBgFill=\"1\">"), (false, false), "with one its fill does");
    }

    /// They move the words, as high as the file says they are.
    #[test]
    fn empty_lines_above_and_below_the_words_are_kept_where_they_move_them() {
        let words = |anchor: &str, body: &str| {
            let shape = text_shape("T", "", &xfrm(0, 0, 4000000, 2000000), body);
            let shape = shape.replace("<a:bodyPr/>", &format!("<a:bodyPr{anchor}/>"));
            let read = read(&one_slide(&shape), "L.pptx", 300, &mut numbered_saver(), &on).unwrap();
            let ObjectKind::Text { text, spans, .. } = read.slides[0].objects[1].kind.clone() else {
                panic!("no words")
            };
            let small =
                spans.iter().map(|span| (span.start, span.end, span.style.size.map(f32::round))).collect::<Vec<_>>();
            (text, small)
        };
        let line = "<a:p><a:r><a:rPr sz=\"3200\"/><a:t>Grace</a:t></a:r></a:p>";
        let empty = "<a:p><a:endParaRPr sz=\"3200\"/></a:p>";
        let body = format!("{empty}{line}{empty}{empty}");
        assert_eq!(words("", &body), ("\nGrace".to_owned(), vec![]));
        assert_eq!(words(" anchor=\"t\"", &body).0, "\nGrace");
        assert_eq!(words(" anchor=\"ctr\"", &body).0, "\nGrace\n\n");
        assert_eq!(words(" anchor=\"b\"", &body).0, "\nGrace\n\n");
        // A lower one between two lines is as low as that.
        let low = "<a:p><a:endParaRPr sz=\"1000\"/></a:p>";
        let size = (10.0 * 12700.0 * 1920.0 / 9144000.0_f32).round();
        assert_eq!(words("", &format!("{line}{low}{line}")), ("Grace\n\nGrace".to_owned(), vec![(6, 7, Some(size))]));
        // Without words there is no box of words, however many empty lines.
        let none = text_shape("T", "", &xfrm(0, 0, 4000000, 2000000), &empty.repeat(3));
        let read = read(&one_slide(&none), "L.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert_eq!(read.slides[0].objects.len(), 1);
    }

    #[test]
    fn words_that_do_not_wrap_get_a_box_as_wide_as_their_lines() {
        let come = |place: &str, wrap: &str, align: &str, words: &str, more: &str| {
            let words =
                format!("<a:p><a:pPr algn=\"{align}\"/><a:r><a:rPr sz=\"3200\"/><a:t>{words}</a:t></a:r></a:p>");
            let shape = text_shape("T", "", &format!("{place}{more}"), &words);
            let shape = shape
                .replace("<a:bodyPr/>", &format!("<a:bodyPr{wrap}/>"))
                .replace("<p:cNvSpPr/>", "<p:cNvSpPr txBox=\"1\"/>");
            let read = read(&one_slide(&shape), "W.pptx", 300, &mut numbered_saver(), &on).unwrap();
            read.slides[0].objects[1..].to_vec()
        };
        let line = "Amazing grace, how sweet the sound";
        let none = " wrap=\"none\"";
        // In the middle of the slide, a third of its width.
        let place = xfrm(3048000, 2000000, 3048000, 600000);
        let was = SlideRect { x: 640.0, y: 420.0, w: 640.0, h: 126.0 };
        let near = |a: f32, b: f32| (a - b).abs() < 0.5;
        let frame = |objects: &[Object]| objects.last().unwrap().frame.unwrap();
        let same = |a: SlideRect, b: SlideRect| near(a.x, b.x) && near(a.w, b.w);
        assert!(same(frame(&come(&place, "", "l", line, "")), was), "one that wraps stays as it is");
        assert!(same(frame(&come(&place, none, "l", "Amen", "")), was), "so does one with room");
        let left = frame(&come(&place, none, "l", line, ""));
        assert!(near(left.x, 640.0) && left.w > 1000.0, "{left:?}");
        let right = frame(&come(&place, none, "r", line, ""));
        assert!(near(right.x + right.w, 1280.0) && right.w > 1000.0, "{right:?}");
        let middle = frame(&come(&place, none, "ctr", line, ""));
        assert!(near(middle.x + middle.w / 2.0, 960.0) && middle.w > 1000.0, "{middle:?}");
        // Never past the slide: there it breaks.
        let long = frame(&come(&place, none, "l", &line.repeat(4), ""));
        assert!(near(long.x, 640.0) && near(long.x + long.w, 1920.0), "{long:?}");
        // But for a hair too narrow it grows by that; one that wraps isn't touched, however narrow.
        let short_line = "Amazing grace, how sweet";
        let shorter = frame(&come(&place, none, "l", short_line, ""));
        assert!(shorter.w > 700.0 && shorter.x + shorter.w < 1900.0, "all of it on the slide: {shorter:?}");
        let need = (shorter.w - 38.4) / 1.03 + 38.4;
        let box_of = |wide: f32, wrap: &str, words: &str| {
            let place = xfrm(1000000, 2000000, (wide / 0.00021) as i64, 600000);
            come(&place, wrap, "l", words, &format!("<a:prstGeom prst=\"rect\"/>{RED_FILL}"))
        };
        for short in [0.3, -0.2, need * 0.01] {
            let [one] = &box_of(need - short, none, short_line)[..] else { panic!("{short}: one box") };
            let grown = one.frame.unwrap().w;
            assert!(grown > need + 0.5 && grown < need + 1.5, "{short}: {grown} for {need}");
        }
        let [one] = &box_of(31.5, "", "1")[..] else { panic!("one box") };
        assert!(near(one.frame.unwrap().w, 31.5));
        // Capitals are as wide as they are drawn.
        let low = frame(&come(&place, none, "l", "good worship room", ""));
        let words = "good worship room</a:t></a:r></a:p>";
        let caps = text_shape("T", "", &place, &format!("<a:p><a:r><a:rPr sz=\"3200\" cap=\"all\"/><a:t>{words}"));
        let caps = caps.replace("<a:bodyPr/>", "<a:bodyPr wrap=\"none\"/>");
        let read = read(&one_slide(&caps), "W.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert!(read.slides[0].objects[1].frame.unwrap().w > low.w + 20.0);
        // On its side it grows along its words, from where they begin: here downwards, to the edge.
        let turned = frame(&come(&place.replace("<a:xfrm>", "<a:xfrm rot=\"5400000\">"), none, "l", line, ""));
        assert!(turned.w > 800.0 && near(turned.x + turned.w / 2.0, 960.0), "{turned:?}");
        assert!(turned.y + (turned.h + turned.w) / 2.0 < 1080.5, "{turned:?}");
        let top = |frame: SlideRect| frame.y + (frame.h - frame.w) / 2.0;
        assert!(near(top(turned), top(was)), "{turned:?}");
        // A filled box stays as wide as it is, under the words.
        let filled = come(&place, none, "l", line, &format!("<a:prstGeom prst=\"rect\"/>{RED_FILL}"));
        let [under, words] = &filled[..] else { panic!("two") };
        assert!(same(under.frame.unwrap(), was) && under.fill.is_some() && words.fill.is_none());
        assert_eq!(come(&place, none, "l", "Amen", &format!("<a:prstGeom prst=\"rect\"/>{RED_FILL}")).len(), 1);
    }

    /// A song's line a little too long is made smaller to stay on one row. PowerPoint breaks it.
    #[test]
    fn words_that_fit_with_their_lines_broken_keep_their_size() {
        let come_as = |more: &str, wide: f32, high: i64| {
            let words =
                format!("<a:p><a:r><a:rPr sz=\"3200\"/><a:t>Three things are needed here</a:t></a:r></a:p>{more}");
            let shape = text_shape("Words", "", &xfrm(0, 0, (wide / 0.00021) as i64, high), &words)
                .replace("<a:bodyPr/>", "<a:bodyPr><a:normAutofit/></a:bodyPr>");
            let read = read(&one_slide(&shape), "K.pptx", 300, &mut numbered_saver(), &on).unwrap();
            let object = read.slides[0].objects.last().unwrap().clone();
            let slide = Slide::new(vec![object.clone()]);
            let (mut fonts, mut size, size_there) = (sp_render::Fonts::new(), 0.0, 32.0 * 1080.0 / 405.0);
            sp_render::measure_words(&mut fonts, &slide, &sp_model::Theme::builtin(), &mut |_, words| {
                size = words.size / size_there;
                true
            });
            let ObjectKind::Text { style, .. } = object.kind else { panic!("words") };
            (style.scaling, size)
        };
        let more = "<a:p><a:r><a:rPr sz=\"3200\"/><a:t>Water</a:t></a:r></a:p>";
        let come = |wide: f32, high: i64| come_as(more, wide, high);
        // How wide the longer line is: the narrowest box in which nothing has to give.
        let one_row = (300..1900).step_by(4).map(|wide| wide as f32).find(|wide| come(*wide, 1100000).1 > 0.99);
        let line = one_row.expect("a width it fits") - 38.4;
        assert_eq!(come(line * 0.8 + 38.4, 4000000), (Some(Scaling::None), 1.0), "broken, at its size");
        // One that lacks a hair for that is a hair smaller, and never as small as on one row.
        let enough = (1100000..3000000).step_by(10000).find(|high| come(line * 0.8 + 38.4, *high).1 == 1.0);
        let (scaling, size) = come(line * 0.8 + 38.4, enough.expect("a height it fits") - 20000);
        assert!(scaling == Some(Scaling::None) && size > 0.9 && size < 1.0, "a hair too high: {size}");
        let (scaling, size) = come(line * 0.8 + 38.4, 1100000);
        assert!(scaling == Some(Scaling::TextDown) && size < 0.9, "no room for the broken line: {size}");
        assert_eq!(come(line * 0.5 + 38.4, 4000000), (Some(Scaling::TextDown), 1.0), "broken either way");
        let (scaling, size) = come(line * 0.96 + 38.4, 4000000);
        assert!(scaling == Some(Scaling::TextDown) && size > 0.9, "a hair too long stays on its row: {size}");
        assert_eq!(come(line * 1.2 + 38.4, 4000000), (Some(Scaling::TextDown), 1.0), "one with room");
        let (scaling, size) = come_as("", line * 0.8 + 38.4, 4000000);
        assert!(scaling == Some(Scaling::TextDown) && size < 0.9, "a title stays on one row: {size}");
    }

    /// Where PowerPoint lets empty lines run past the box, ours would make the words smaller for them.
    #[test]
    fn empty_lines_around_the_words_never_make_them_smaller() {
        let come = |high: i64, fit: &str| {
            let words = "<a:p><a:br/><a:r><a:rPr sz=\"4000\"/><a:t>Grace to you</a:t></a:r><a:br/>\
                         <a:r><a:rPr sz=\"4000\" b=\"1\"/><a:t>Peace</a:t></a:r><a:br/><a:endParaRPr sz=\"4000\"/></a:p>";
            let shape = text_shape("Title", "", &xfrm(0, 0, 8000000, high), words)
                .replace("<a:bodyPr/>", &format!("<a:bodyPr anchor=\"ctr\">{fit}</a:bodyPr>"));
            let read = read(&one_slide(&shape), "E.pptx", 300, &mut numbered_saver(), &on).unwrap();
            let object = read.slides[0].objects.last().unwrap().clone();
            let ObjectKind::Text { text, spans, .. } = object.kind else { panic!("words") };
            let bold = spans.iter().find(|span| span.style.weight.is_some()).map(|span| (span.start, span.end));
            (text, bold)
        };
        let shrinks = "<a:normAutofit fontScale=\"90000\"/>";
        assert_eq!(
            come(1400000, shrinks),
            ("Grace to you\nPeace".to_owned(), Some((13, 18))),
            "too low for all the lines"
        );
        let all = ("\nGrace to you\nPeace\n".to_owned(), Some((14, 19)));
        assert_eq!(come(4000000, shrinks), all, "room for all of them");
        assert_eq!(come(1400000, ""), all, "words that keep their size run past it, as there");
    }

    #[test]
    fn a_filled_box_without_words_is_there() {
        let come = |ph: &str, look: &str| {
            let shape = text_shape("Empty", ph, &format!("{}{look}", xfrm(0, 0, 4000000, 2000000)), "<a:p/>");
            let shape = shape.replace("<p:cNvSpPr/>", "<p:cNvSpPr txBox=\"1\"/>");
            let read = read(&one_slide(&shape), "E.pptx", 300, &mut numbered_saver(), &on).unwrap();
            assert!(read.check.is_empty(), "{:?}", read.check);
            read.slides[0].objects[1..].to_vec()
        };
        for ph in ["", "<p:ph type=\"body\" idx=\"1\"/>"] {
            let filled = come(ph, RED_FILL);
            let [only] = &filled[..] else { panic!("{ph}: {}", filled.len()) };
            assert!(matches!(only.kind, ObjectKind::Shape { .. }) && only.fill == Some(Rgba::rgb(255, 0, 0)));
            assert!(come(ph, "").is_empty(), "nothing to see, nothing there");
        }
        // One the slide leaves as its layout has it isn't shown until there is something in it.
        let on_layout = |own: &str, words: &str| {
            let ph = "<p:ph type=\"body\" idx=\"7\"/>";
            let place = xfrm(0, 0, 4000000, 2000000);
            let line = "<a:ln w=\"12700\"><a:solidFill><a:srgbClr val=\"00FF00\"/></a:solidFill></a:ln>";
            let its = text_shape("Its", ph, &format!("{place}{RED_FILL}{line}"), "<a:p/>");
            let layout = format!("<p:sldLayout {NS}><p:cSld><p:spTree>{its}</p:spTree></p:cSld></p:sldLayout>");
            let deck = one_slide(&text_shape("Empty", ph, own, words));
            let deck = with_part(&deck, "ppt/slideLayouts/slideLayout1.xml", &layout);
            let read = read(&deck, "E.pptx", 300, &mut numbered_saver(), &on).unwrap();
            read.slides[0].objects[1..].to_vec()
        };
        assert!(on_layout("", "<a:p/>").is_empty() && on_layout("", "<a:p><a:endParaRPr/></a:p>").is_empty());
        for something in ["<a:p><a:r><a:t>Amen</a:t></a:r></a:p>", "<a:p><a:r><a:t> </a:t></a:r></a:p>", "<a:p/><a:p/>"]
        {
            let filled = on_layout("", something);
            assert_eq!(filled.len(), 1, "{something}");
            assert!(filled[0].fill == Some(Rgba::rgb(255, 0, 0)) && filled[0].stroke.is_some(), "{something}");
        }
        let moved = format!("{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>", xfrm(0, 0, 3000000, 2000000));
        assert!(on_layout(&moved, "<a:p/>").is_empty(), "only moved");
        let lined =
            on_layout("<a:ln w=\"25400\"><a:solidFill><a:srgbClr val=\"0000FF\"/></a:solidFill></a:ln>", "<a:p/>");
        assert_eq!((lined.len(), lined[0].fill), (1, Some(Rgba::rgb(255, 0, 0))), "the slide gave it a line");
    }

    #[test]
    fn one_letters_own_look_is_not_the_whole_boxes() {
        let look = "<a:rPr spc=\"600\"><a:effectLst><a:outerShdw><a:srgbClr val=\"000000\"/></a:outerShdw></a:effectLst></a:rPr>";
        let run = |look: &str, words: &str| format!("<a:r>{look}<a:t>{words}</a:t></a:r>");
        let style = |runs: String| {
            let shape = text_shape("T", "", &xfrm(0, 0, 4000000, 800000), &format!("<a:p>{runs}</a:p>"));
            let read = read(&one_slide(&shape), "L.pptx", 300, &mut numbered_saver(), &on).unwrap();
            text_of(&read.slides[0].objects[1]).1.clone()
        };
        let one = style(run(look, "O") + &run("", "come all ye faithful"));
        assert_eq!((one.shadow, one.letter_spacing), (Some(false), Some(0.0)));
        let most = style(run("", "O") + &run(look, "come all ye faithful"));
        assert!(most.shadow == Some(true) && most.letter_spacing.unwrap() > 1.0, "{most:?}");
    }

    #[test]
    fn an_empty_list_of_effects_takes_the_themes_shadow_away_and_style_nought_has_none() {
        let theme = "<a:fmtScheme name=\"x\"><a:effectStyleLst><a:effectStyle><a:effectLst><a:outerShdw dist=\"12700\"><a:srgbClr val=\"000000\"/></a:outerShdw></a:effectLst></a:effectStyle></a:effectStyleLst>";
        let casts = |own: &str, idx: &str| {
            let shape = format!(
                "<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"S\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:prstGeom prst=\"rect\"/>{RED_FILL}{own}</p:spPr>\
                 <p:style><a:effectRef idx=\"{idx}\"><a:srgbClr val=\"000000\"/></a:effectRef></p:style></p:sp>",
                xfrm(0, 0, 1000000, 1000000)
            );
            let deck = one_slide(&shape);
            let had = unzip_all(&deck).into_iter().find(|(name, _)| name == "ppt/theme/theme1.xml").unwrap().1;
            let had = String::from_utf8(had).unwrap();
            assert!(had.contains("<a:fmtScheme name=\"x\">"));
            let deck = with_part(&deck, "ppt/theme/theme1.xml", &had.replace("<a:fmtScheme name=\"x\">", theme));
            read(&deck, "E.pptx", 300, &mut numbered_saver(), &on).unwrap().slides[0].objects[1].shadow.is_some()
        };
        assert!(casts("", "1"));
        assert!(!casts("<a:effectLst/>", "1") && !casts("", "0") && !casts("", "9"));
    }

    #[test]
    fn a_shape_takes_its_look_from_the_themes_own_styles_and_keeps_its_corners() {
        let shape = |preset: &str, more: &str| {
            format!(
                "<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"S\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}{preset}</p:spPr>\
                 <p:style><a:lnRef idx=\"2\"><a:srgbClr val=\"00FF00\"/></a:lnRef><a:fillRef idx=\"2\"><a:srgbClr val=\"800000\"/></a:fillRef>\
                 <a:effectRef idx=\"1\"><a:srgbClr val=\"000000\"/></a:effectRef></p:style>{more}</p:sp>",
                xfrm(0, 0, 1000000, 1000000)
            )
        };
        let picture = |preset: &str| {
            format!(
                "<p:pic><p:nvPicPr><p:cNvPr id=\"6\" name=\"P\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId2\"/></p:blipFill><p:spPr>{}{preset}</p:spPr></p:pic>",
                xfrm(0, 0, 1000000, 1000000)
            )
        };
        let round =
            "<a:prstGeom prst=\"roundRect\"><a:avLst><a:gd name=\"adj\" fmla=\"val 25000\"/></a:avLst></a:prstGeom>";
        let shapes = shape("<a:prstGeom prst=\"roundRect\"/>", "")
            + &shape(round, "")
            + &picture(round)
            + &picture("<a:prstGeom prst=\"ellipse\"/>");
        let deck = frame(
            &[(String::new(), slide("", "", &shapes), vec![("rId2", "image", "../media/image1.png")])],
            vec![("ppt/media/image1.png".to_owned(), picture_bytes())],
        );
        let styles = "<a:fmtScheme name=\"x\"><a:fillStyleLst><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>\
             <a:gradFill><a:gsLst><a:gs pos=\"0\"><a:schemeClr val=\"phClr\"/></a:gs><a:gs pos=\"100000\"><a:schemeClr val=\"phClr\"><a:lumMod val=\"50000\"/></a:schemeClr></a:gs></a:gsLst></a:gradFill></a:fillStyleLst>\
             <a:lnStyleLst><a:ln w=\"6350\"/><a:ln w=\"25400\"/></a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst>\
             <a:outerShdw dist=\"12700\" dir=\"5400000\"><a:schemeClr val=\"phClr\"/></a:outerShdw></a:effectLst></a:effectStyle></a:effectStyleLst>";
        let theme = unzip_all(&deck).into_iter().find(|(name, _)| name == "ppt/theme/theme1.xml").unwrap().1;
        let theme = String::from_utf8(theme).unwrap().replace("<a:fmtScheme name=\"x\">", styles);
        let read =
            read(&with_part(&deck, "ppt/theme/theme1.xml", &theme), "S.pptx", 300, &mut numbered_saver(), &on).unwrap();
        let [_, usual, set, rounded, circle] = &read.slides[0].objects[..] else {
            panic!("{:?}", read.slides[0].objects)
        };
        assert_eq!(
            (usual.fill, usual.gradient.as_ref().unwrap().to),
            (Some(Rgba::rgb(128, 0, 0)), Rgba::rgb(64, 0, 0))
        );
        assert!(
            (usual.stroke.unwrap().width - 25_400.0 * 1920.0 / 9_144_000.0).abs() < 0.01,
            "the theme's second line"
        );
        assert_eq!(usual.shadow.map(|cast| cast.angle), Some(270.0), "straight down");
        let corner =
            |object: &Object| object.kind.corner().or(object.kind.image_mask().map(|(_, corner)| corner)).unwrap();
        assert!((corner(usual) - 0.16667).abs() < 0.0001 && corner(set) == 0.25 && corner(rounded) == 0.25);
        assert_eq!(rounded.kind.image_mask().unwrap().0, ImageMask::Rounded);
        assert_eq!(circle.kind.image_mask().unwrap().0, ImageMask::Circle);
    }

    #[test]
    fn a_slide_to_check_keeps_its_reason_in_its_saved_data_until_it_is_marked() {
        let mut read = read(&sample(), "Sample.pptx", 300, &mut numbered_saver(), &on).unwrap();
        crate::deck::mark_to_check(&mut read.slides, &read.check);
        let checked: Vec<usize> =
            read.slides.iter().enumerate().filter(|(_, s)| s.check.is_some()).map(|(at, _)| at + 1).collect();
        assert_eq!(checked, [3, 4], "the slides the notice names, and no others");
        assert!(read.slides[2].check.as_deref().unwrap().contains("a chart came in as its picture"));
        // Saved and read back, as a restart does: the reason is still there.
        let saved = serde_json::to_string(&read.slides).unwrap();
        let back: Vec<Slide> = serde_json::from_str(&saved).unwrap();
        assert_eq!(back[2].check, read.slides[2].check);
        assert!(!saved.contains("\"check\":null"), "a slide with nothing to check saves no field");
        // A slide saved before there was a check reads back with none.
        let older = serde_json::to_string(&Slide::new(Vec::new())).unwrap();
        assert!(!older.contains("check"));
        assert_eq!(serde_json::from_str::<Slide>(&older).unwrap().check, None);
    }

    /// Testing aid: `SP_WRITE_SAMPLE_PPTX=<file>` writes the five-slide deck these tests read, to
    /// try the app with (slides 2 to 4 are the ones to check).
    #[test]
    #[ignore = "writes a sample deck to try the app with; needs SP_WRITE_SAMPLE_PPTX"]
    fn write_the_sample_deck() {
        let Some(path) = std::env::var_os("SP_WRITE_SAMPLE_PPTX") else { return };
        std::fs::write(path, sample()).unwrap();
    }

    /// Testing aid: `SP_LOOK_AT_PPTX=<deck> SP_LOOK_AT_PPTX_IN=<folder>` reads any deck and leaves
    /// a picture of each slide as the screens show it, also after each press, and `slides.json` with all
    /// that came in.
    #[test]
    #[ignore = "draws a deck's slides to look at; needs SP_LOOK_AT_PPTX and SP_LOOK_AT_PPTX_IN"]
    fn draw_a_deck_to_look_at() {
        let (Some(deck), Some(folder)) = (std::env::var_os("SP_LOOK_AT_PPTX"), std::env::var_os("SP_LOOK_AT_PPTX_IN"))
        else {
            return;
        };
        let folder = std::path::PathBuf::from(folder);
        std::fs::create_dir_all(&folder).unwrap();
        let began = std::time::Instant::now();
        let mut read = crate::deck::read_pptx(&std::fs::read(deck).unwrap(), "Deck.pptx", &folder, &on).unwrap();
        println!("{} slides read in {} ms", read.slides.len(), began.elapsed().as_millis());
        for (number, why) in &read.check {
            println!("slide {number}: {}", why.join("; "));
        }
        crate::deck::mark_to_check(&mut read.slides, &read.check);
        std::fs::write(folder.join("slides.json"), serde_json::to_vec_pretty(&read.slides).unwrap()).unwrap();
        for file in read.slides.iter_mut().flat_map(|slide| &mut slide.objects).filter_map(|o| match &mut o.kind {
            ObjectKind::Image { file, .. } => Some(file),
            _ => None,
        }) {
            *file = folder.join(&*file).to_string_lossy().into_owned();
        }
        sp_render::set_picture_loader(crate::images::load);
        let (mut fonts, theme, (w, h)) = (sp_render::Fonts::new(), sp_model::Theme::builtin(), (1920, 1080));
        let mut painter = sp_render::ProcessorPainter::new();
        // (Before its first press and after each, where the slide has any.)
        let states = read.slides.iter().enumerate().flat_map(|(at, slide)| {
            let presses = slide.clicks().len();
            let after = move |press: usize| (at, slide, (press <= presses).then_some(press));
            let first = if presses == 0 && !slide.starts_by_itself() { 1 } else { 0 };
            (first..=presses).map(after).chain([(at, slide, None)])
        });
        for (at, slide, press) in states {
            let shown = press.map(|press| slide.built(&theme, sp_model::BuildClock::settled(press)).0);
            let built = sp_render::build_scene(&mut fonts, Some(shown.as_ref().unwrap_or(slide)), &theme, w, h);
            let pixels = painter.paint(&built.scene, w, h, false, &[]).expect("painted").to_vec();
            let press = press.map(|press| format!("-press-{press:02}")).unwrap_or_default();
            let file = std::fs::File::create(folder.join(format!("slide-{:03}{press}.png", at + 1))).unwrap();
            let mut png = png::Encoder::new(std::io::BufWriter::new(file), w, h);
            png.set_color(png::ColorType::Rgba);
            png.set_depth(png::BitDepth::Eight);
            png.write_header().and_then(|mut to| to.write_image_data(&pixels)).expect("written");
        }
    }

    #[test]
    fn hidden_slides_come_in_disabled_and_notes_come_into_the_slide() {
        let read = read(&sample(), "Sample.pptx", 300, &mut numbered_saver(), &on).unwrap();
        let enabled: Vec<bool> = read.slides.iter().map(|s| s.enabled).collect();
        assert_eq!(enabled, [true, true, true, false, true]);
        assert_eq!(read.slides[4].notes.as_deref(), Some("Remember to pray.\nThen the offering."));
        assert_eq!(read.slides[0].notes, None);
    }

    #[test]
    fn a_picture_used_on_two_slides_is_kept_once() {
        let mut kept = Vec::new();
        let mut save = |_: &[u8], ending: &str, _: Option<[f32; 4]>| {
            kept.push(ending.to_owned());
            Ok((format!("only.{ending}"), 2))
        };
        let _ = read(&sample(), "Sample.pptx", 300, &mut save, &on).unwrap();
        assert_eq!(kept.len(), 1, "slides 2 and 3 show the same picture");
    }

    #[test]
    fn a_wide_slide_is_scaled_and_a_four_by_three_one_is_centred() {
        let g = Geometry::new(9144000.0, 6858000.0);
        let whole = g.rect([0.0, 0.0, 9144000.0, 6858000.0]);
        assert!((whole.h - 1080.0).abs() < 0.01 && (whole.w - 1440.0).abs() < 0.01 && (whole.x - 240.0).abs() < 0.01);
        let g = Geometry::new(12192000.0, 6858000.0);
        let whole = g.rect([0.0, 0.0, 12192000.0, 6858000.0]);
        assert!((whole.w - 1920.0).abs() < 0.01 && whole.x.abs() < 0.01);
    }

    #[test]
    fn a_deck_that_declares_a_document_type_or_nests_too_deeply_is_not_read() {
        let entity =
            "<!DOCTYPE x [<!ENTITY e SYSTEM \"file:///etc/hosts\">]><p:sld xmlns:p=\"p\"><p:cSld>&e;</p:cSld></p:sld>";
        assert!(parse(entity).is_none(), "no document type is accepted, so no entity is ever read");
        let deep = format!("{}{}", "<a:x>".repeat(200), "</a:x>".repeat(200));
        assert!(parse(&format!("<r xmlns:a=\"a\">{deep}</r>")).is_none());
        let wide: String = (0..100).map(|n| format!(" a{n}=\"1\"")).collect();
        assert!(parse(&format!("<r{wide}/>")).is_none());
        assert!(parse("<r a=\"1\"><c/></r>").is_some());
    }

    #[test]
    fn a_part_with_too_many_namespaces_in_scope_is_not_read_and_a_slide_full_of_shapes_is() {
        let declared =
            |from: usize, n: usize| -> String { (from..from + n).map(|n| format!(" xmlns:p{n}=\"u\"")).collect() };
        // 64 in scope at once are read; 65 are not.
        let part = |inner: usize| format!("<r{}><c{}/></r>", declared(0, 32), declared(32, inner));
        assert!(parse(&part(32)).is_some(), "64 in scope");
        assert!(parse(&part(33)).is_none(), "65 in scope");
        // A slide of 500 shapes, each declaring its extension's namespace: read.
        let shape = "<p:sp><a:ext><a16:creationId xmlns:a16=\"u16\" id=\"1\"/></a:ext></p:sp>";
        let slide = |shapes: usize| format!("<p:sld xmlns:a=\"a\" xmlns:p=\"p\">{}</p:sld>", shape.repeat(shapes));
        assert!(parse(&slide(500)).is_some(), "side by side, three in scope");
        assert!(parse(&slide(MOST_NAMESPACES - 2)).is_some(), "the most a part may have");
        assert!(parse(&slide(MOST_NAMESPACES - 1)).is_none(), "one more");
        // Elements one inside another, each declaring a prefix, 2,000 deep: the reader's time
        // grows with the cube of the depth, so the part is refused before it is read.
        let open: String = (0..2_000).map(|n| format!("<a xmlns:p{n}=\"u\">")).collect();
        let deep = format!("<r>{open}{}</r>", "</a>".repeat(2_000));
        let began = std::time::Instant::now();
        assert!(parse(&deep).is_none());
        let took = began.elapsed();
        assert!(took < std::time::Duration::from_secs(1), "refused before it is read, not after {took:?}");
    }

    #[test]
    fn a_slide_with_an_entity_is_left_empty_and_named_not_read() {
        let hostile =
            "<!DOCTYPE x [<!ENTITY e SYSTEM \"file:///etc/hosts\">]><p:sld xmlns:p=\"p\"><p:cSld>&e;</p:cSld></p:sld>";
        let mut bytes = zip_without(&sample(), "ppt/slides/slide1.xml");
        let mut parts = unzip_all(&bytes);
        parts.push(("ppt/slides/slide1.xml".to_owned(), hostile.as_bytes().to_vec()));
        bytes = zipped(&parts);
        let read = read(&bytes, "Hostile.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert!(read.slides[0].objects.is_empty());
        assert!(read.check.iter().any(|(n, why)| *n == 1 && why.join("; ").contains("couldn't be read")));
    }

    #[test]
    fn slide_attribute_limit_counts_namespace_declarations() {
        let read_slide = |count| {
            // The slide root also declares four namespaces, which roxmltree exposes separately.
            let attrs: String = (0..count - 4).map(|n| format!(" a{n}=\"1\"")).collect();
            let shape = text_shape("Title", "<p:ph type=\"title\"/>", "", "<a:p><a:r><a:t>Welcome</a:t></a:r></a:p>");
            let bytes = frame(&[(String::new(), slide(&attrs, "", &shape), vec![])], vec![]);
            read(&bytes, "Slide.pptx", 300, &mut numbered_saver(), &on).unwrap()
        };
        let accepted = read_slide(64);
        assert!(accepted.check.is_empty());
        assert!(
            accepted.slides[0]
                .objects
                .iter()
                .any(|object| { matches!(&object.kind, ObjectKind::Text { text, .. } if text == "Welcome") })
        );
        let refused = read_slide(65);
        assert!(refused.slides[0].objects.is_empty());
        assert!(refused.check.iter().any(|(n, why)| *n == 1 && why.join("; ").contains("couldn't be read")));
    }

    pub(super) fn unzip_all(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        (0..zip.len())
            .map(|at| {
                let mut entry = zip.by_index(at).unwrap();
                let mut read = Vec::new();
                std::io::Read::read_to_end(&mut entry, &mut read).unwrap();
                (String::from_utf8_lossy(entry.name_raw()).into_owned(), read)
            })
            .collect()
    }

    fn zip_without(bytes: &[u8], gone: &str) -> Vec<u8> {
        let kept: Vec<_> = unzip_all(bytes).into_iter().filter(|(name, _)| name != gone).collect();
        zipped(&kept)
    }

    #[test]
    fn a_zip_bomb_is_refused_and_so_are_overlapping_entries() {
        // An entry that unpacks to more than the limit allows, from a few kilobytes.
        let mut parts = unzip_all(&sample());
        parts.push(("ppt/slides/bomb.xml".to_owned(), vec![b' '; 70 * 1024 * 1024]));
        let bomb = zipped(&parts);
        assert!(bomb.len() < 200 * 1024, "{} bytes", bomb.len());
        let refused = read(&bomb, "Bomb.pptx", 300, &mut numbered_saver(), &on).unwrap_err();
        assert!(refused.contains("unpacks to more than any presentation"), "{refused}");

        let honest = zipped(&[
            ("ppt/presentation.xml".to_owned(), b"<p/>".to_vec()),
            ("ppt/slides/a.xml".to_owned(), b"<p/>".to_vec()),
        ]);
        assert!(read(&honest, "Honest.pptx", 300, &mut numbered_saver(), &on).is_ok());
        let mut overlapping = honest;
        let u16_at = |bytes: &[u8], at: usize| usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]));
        let u32_at = |bytes: &[u8], at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        let end = overlapping.len() - 22;
        let first = u32_at(&overlapping, end + 16);
        let second = first
            + 46
            + u16_at(&overlapping, first + 28)
            + u16_at(&overlapping, first + 30)
            + u16_at(&overlapping, first + 32);
        let offset = overlapping[first + 42..first + 46].to_vec();
        overlapping[second + 42..second + 46].copy_from_slice(&offset);
        let refused = read(&overlapping, "Overlap.pptx", 300, &mut numbered_saver(), &on).unwrap_err();
        assert!(refused.contains("overlap"), "{refused}");
        assert!(
            read(b"not a zip at all", "Text.pptx", 300, &mut numbered_saver(), &on)
                .unwrap_err()
                .contains("isn't a .pptx")
        );
        let no_presentation = zipped(&[("hello.txt".to_owned(), b"hi".to_vec())]);
        assert!(
            read(&no_presentation, "Other.pptx", 300, &mut numbered_saver(), &on)
                .unwrap_err()
                .contains("no presentation")
        );
    }

    #[test]
    fn a_picture_over_the_size_limit_is_left_out_and_its_slide_named() {
        let mut parts = unzip_all(&sample());
        parts.retain(|(name, _)| name != "ppt/media/image1.png");
        parts.push(("ppt/media/image1.png".to_owned(), vec![0; LARGEST_PICTURE + 1]));
        let read = read(&zipped(&parts), "Huge.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert!(read.slides[1].objects.iter().all(|o| !matches!(o.kind, ObjectKind::Image { .. })));
        let why = &read.check.iter().find(|(n, _)| *n == 2).unwrap().1.join("; ");
        assert!(why.contains("background picture"), "{why}");
    }

    #[test]
    fn names_in_a_zip_are_only_keys_and_never_climb_out_of_the_package() {
        assert_eq!(resolve("ppt/slides", "../media/a.png").as_deref(), Some("ppt/media/a.png"));
        assert_eq!(resolve("ppt/slides", "/ppt/media/a.png").as_deref(), Some("ppt/media/a.png"));
        assert_eq!(resolve("ppt/slides", "../../../etc/passwd"), None);
    }

    #[test]
    fn a_forty_slide_deck_is_read_at_once() {
        let slides: Vec<_> = (0..40)
            .map(|n| {
                (
                    String::new(),
                    slide(
                        "",
                        "",
                        &text_shape(
                            "Title",
                            "<p:ph type=\"title\"/>",
                            "",
                            &format!("<a:p><a:r><a:t>Slide {n}</a:t></a:r></a:p>"),
                        ),
                    ),
                    vec![],
                )
            })
            .collect();
        let bytes = frame(&slides, vec![]);
        let started = std::time::Instant::now();
        let read = read(&bytes, "Forty.pptx", 300, &mut numbered_saver(), &on).unwrap();
        eprintln!("40 slides read in {} ms", started.elapsed().as_millis());
        assert_eq!(read.slides.len(), 40);
        assert!(read.check.is_empty());
    }

    /// `deck` with its part `name` as `body` instead.
    pub(super) fn with_part(deck: &[u8], name: &str, body: &str) -> Vec<u8> {
        let mut parts = unzip_all(deck);
        parts.iter_mut().find(|(at, _)| at == name).unwrap().1 = body.as_bytes().to_vec();
        zipped(&parts)
    }

    pub(super) fn one_slide(shapes: &str) -> Vec<u8> {
        frame(&[(String::new(), slide("", "", shapes), vec![])], vec![])
    }

    /// Reads a deck within limits of its own, and says what it held.
    pub(super) fn read_counted(deck: &[u8], most: Amounts, stop: &dyn Fn() -> bool) -> (Result<Read, String>, Amounts) {
        let counts = Counts::new(most, stop);
        let read = read_within(deck, "Deck.pptx", 300, &mut numbered_saver(), None, &counts);
        (read, counts.now.get())
    }

    pub(super) const TOO_MUCH: &str = "Deck.pptx unpacks to more than any presentation, so it wasn't read.";

    #[test]
    fn a_slide_listed_300_times_is_counted_each_time_and_its_layout_is_kept_once() {
        let shape = text_shape("T", "<p:ph type=\"title\"/>", "", "<a:p><a:r><a:t>Grace</a:t></a:r></a:p>");
        let once = one_slide(&shape);
        let ids: String = (0..300).map(|n| format!("<p:sldId id=\"{}\" r:id=\"rId2\"/>", 256 + n)).collect();
        let many = with_part(
            &once,
            "ppt/presentation.xml",
            &format!(
                "<p:presentation {NS}><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx=\"9144000\" cy=\"5143500\"/></p:presentation>"
            ),
        );
        let (one, held_once) = read_counted(&once, MOST, &on);
        assert_eq!(one.unwrap().slides.len(), 1);
        let (all, held) = read_counted(&many, MOST, &on);
        let all = all.unwrap();
        assert_eq!(all.slides.len(), 300);
        assert!(all.slides.iter().all(|slide| text_of(&slide.objects[1]).0 == "Grace"));
        assert_eq!((held.shapes, held.runs), (300 * held_once.shapes, 300));
        assert_eq!(held.kept, held_once.kept, "the layout, the master and the theme are read once");
        assert!(held.nodes > 300 * 10, "each slide is read, and counted, anew: {held:?}");
        // The same deck where fewer shapes are allowed: refused whole, not cut short.
        let (refused, _) = read_counted(&many, Amounts { shapes: held.shapes - 1, ..MOST }, &on);
        assert_eq!(refused.unwrap_err(), TOO_MUCH);
    }

    #[test]
    fn links_are_counted_with_their_whole_paths() {
        const LINKS: usize = 3_000;
        let folder = "s".repeat(2_000);
        let shape = text_shape("T", "", &xfrm(0, 0, 900, 900), "<a:p><a:r><a:t>Grace</a:t></a:r></a:p>");
        let mut parts = unzip_all(&one_slide(&shape));
        parts.retain(|(name, _)| !name.starts_with("ppt/slides/") && name != "ppt/_rels/presentation.xml.rels");
        let (short, at) = (format!("slides/{folder}/a.xml"), format!("ppt/slides/{folder}/a.xml"));
        parts.push(rels("ppt/presentation.xml", &[("rId2", "slide", &short)]));
        parts.push(part(&at, &slide("", "", &shape)));
        let ids: Vec<String> = (0..LINKS).map(|n| format!("r{n}")).collect();
        parts.push(rels(&at, &ids.iter().map(|id| (id.as_str(), "x", "b")).collect::<Vec<_>>()));
        let deck = zipped(&parts);
        let (read, held) = read_counted(&deck, MOST, &on);
        assert_eq!(read.unwrap().slides[0].objects.len(), 2);
        assert!(held.text > LINKS * 2_000, "each link is as long as its folder: {}", held.text);
        let (refused, held) = read_counted(&deck, Amounts { text: 100_000, ..MOST }, &on);
        assert_eq!(refused.unwrap_err(), TOO_MUCH);
        assert!(held.text < 105_000, "it ends at the first link too many: {}", held.text);
    }

    #[test]
    fn outlines_that_are_not_drawn_do_not_count_as_objects() {
        const OUTLINES: usize = 1_000;
        let outline = format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"Leaf\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:custGeom/>\
             <a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill></p:spPr></p:sp>",
            xfrm(0, 0, 900, 900)
        );
        let slides: Vec<TestSlide> = (0..3).map(|_| (String::new(), slide("", "", ""), vec![])).collect();
        let layout = slide("", "", &outline.repeat(OUTLINES))
            .replace("p:sld ", "p:sldLayout ")
            .replace("</p:sld>", "</p:sldLayout>");
        let deck = with_part(&frame(&slides, vec![]), "ppt/slideLayouts/slideLayout1.xml", &layout);
        let (read, held) = read_counted(&deck, Amounts { objects: 3, ..MOST }, &on);
        assert_eq!(read.unwrap().slides.len(), 3);
        assert!(held.shapes > 3 * OUTLINES, "each is looked at on every slide: {held:?}");
        assert_eq!(held.objects, 3, "a background on each slide");
        assert_eq!(read_counted(&deck, Amounts { objects: 2, ..MOST }, &on).0.unwrap_err(), TOO_MUCH);
    }

    /// A shape with an outline of its own: three corners of a box 100 by 100.
    fn outlined(place: &str, properties: &str, more: &str) -> String {
        let point = |step: &str, x: i64, y: i64| format!("<a:{step}><a:pt x=\"{x}\" y=\"{y}\"/></a:{step}>");
        let path = point("moveTo", 0, 0) + &point("lnTo", 100, 50) + &point("lnTo", 0, 100);
        format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"Flag\"/><p:cNvSpPr/><p:nvPr>{more}</p:nvPr></p:nvSpPr><p:spPr>{place}\
             <a:custGeom><a:pathLst><a:path w=\"100\" h=\"100\">{path}<a:close/></a:path></a:pathLst></a:custGeom>{properties}</p:spPr></p:sp>"
        )
    }

    fn all_outlined(read: &Read) -> Vec<&Object> {
        read.slides.iter().flat_map(|slide| &slide.objects).filter(|object| object.outline.is_some()).collect()
    }

    #[test]
    fn a_shape_with_an_outline_of_its_own_is_drawn_with_it_and_not_named() {
        let place =
            xfrm(1000000, 1000000, 2000000, 1000000).replace("<a:xfrm>", "<a:xfrm rot=\"5400000\" flipH=\"1\">");
        let deck = one_slide(&outlined(&place, RED_FILL, ""));
        let read = read(&deck, "Deck.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert!(read.check.is_empty(), "{:?}", read.check);
        let [flag] = all_outlined(&read)[..] else { panic!("one shape") };
        assert_eq!((flag.fill, flag.rotation, flag.flip_h), (Some(Rgba::rgb(255, 0, 0)), 90.0, true));
        assert_eq!(flag.kind, ObjectKind::Shape { shape: Shape::Rectangle, corner: None });
        assert_eq!(flag.outline.as_ref().unwrap().paths()[0].steps.len(), 4);
        // One that is only a line has no fill either, which an older version would fill its box with.
        let line = outlined(&place, &format!("{RED_FILL}<a:ln w=\"12700\">{RED_FILL}</a:ln>"), "")
            .replace("<a:path ", "<a:path fill=\"none\" ");
        let read = read_counted(&one_slide(&line), MOST, &on).0.unwrap();
        let [line] = all_outlined(&read)[..] else { panic!("one shape") };
        assert_eq!((line.fill, line.stroke.is_some()), (None, true));
        // One that can't be worked out stays named.
        let broken = outlined(&place, RED_FILL, "").replace("x=\"100\"", "x=\"nobody\"");
        assert_eq!(check_of(&one_slide(&broken)), ["a shape couldn't be drawn"]);
    }

    #[test]
    fn a_picture_is_cut_to_the_form_the_file_gives_it() {
        let place = xfrm(1000000, 1000000, 2000000, 1000000);
        let read = |shape: &str| {
            let deck = frame(
                &[(String::new(), slide("", "", shape), vec![("rId2", "image", "../media/image1.png")])],
                vec![("ppt/media/image1.png".to_owned(), picture_bytes())],
            );
            let read = read(&deck, "Deck.pptx", 300, &mut numbered_saver(), &on).unwrap();
            let picture = |o: &&Object| matches!(o.kind, ObjectKind::Image { .. });
            let object = read.slides[0].objects.iter().find(picture).expect("a picture").clone();
            (object, read.check.into_iter().flat_map(|(_, said)| said).collect::<Vec<String>>())
        };
        let fill = "<a:blip r:embed=\"rId2\"/><a:stretch><a:fillRect/></a:stretch>";
        let pic = |form: &str| {
            let head = "<p:nvPicPr><p:cNvPr id=\"4\" name=\"Face\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>";
            read(&format!("<p:pic>{head}<p:blipFill>{fill}</p:blipFill><p:spPr>{place}{form}</p:spPr></p:pic>"))
        };
        let named = |name: &str| pic(&format!("<a:prstGeom prst=\"{name}\"><a:avLst/></a:prstGeom>"));
        let steps = |object: &Object| object.outline.as_ref().map(|outline| outline.paths()[0].steps.len());
        // A form drawn by hand, for a picture and for a shape filled with one.
        let flag = outlined(&place, &format!("<a:blipFill>{fill}</a:blipFill>"), "");
        let form = &flag[flag.find("<a:custGeom>").unwrap()..flag.find("<a:blipFill>").unwrap()];
        for (object, check) in [pic(form), read(&flag)] {
            assert_eq!((steps(&object), check), (Some(4), vec![]));
            assert_eq!(object.kind.image_mask(), Some((ImageMask::None, 0.0)));
        }
        // By their names: an ellipse that isn't a circle, one of the editor's shapes, one of ours.
        for (name, long) in [("ellipse", 6), ("diamond", 5), ("hexagon", 7)] {
            let (object, check) = named(name);
            assert_eq!((steps(&object), check), (Some(long), vec![]), "{name}");
        }
        // A box is not cut, and what we don't draw is said.
        for (name, said) in [("rect", vec![]), ("swooshArrow", vec!["a picture isn't cut to its shape".to_owned()])] {
            let (object, check) = named(name);
            assert_eq!((steps(&object), check), (None, said), "{name}");
        }
        let broken = pic(&form.replace("x=\"100\"", "x=\"nobody\""));
        assert_eq!((steps(&broken.0), broken.1.len()), (None, 1));
        // One in two parts isn't cut either: each part would hold the whole picture.
        let path = &form[form.find("<a:path ").unwrap()..form.find("</a:pathLst>").unwrap()];
        let (twice, check) = pic(&form.replace(path, &path.repeat(2)));
        assert_eq!((steps(&twice), check.len()), (None, 1));
    }

    #[test]
    fn a_box_of_words_has_its_own_outline_beneath_them() {
        let body = "<p:txBody><a:bodyPr/><a:p><a:r><a:t>Grace</a:t></a:r></a:p></p:txBody></p:sp>";
        let place = xfrm(1000000, 1000000, 2000000, 1000000);
        let shape =
            outlined(&place, RED_FILL, "").replace("<p:cNvSpPr/>", "<p:cNvSpPr txBox=\"1\"/>").replace("</p:sp>", body);
        let read = read(&one_slide(&shape), "Deck.pptx", 300, &mut numbered_saver(), &on).unwrap();
        assert!(read.check.is_empty(), "{:?}", read.check);
        let objects = &read.slides[0].objects;
        let [.., flag, words] = &objects[..] else { panic!("a shape and words: {objects:?}") };
        assert!(flag.outline.is_some() && flag.fill.is_some());
        assert_eq!((text_of(words).0, words.fill, words.outline.is_none()), ("Grace", None, true));
    }

    #[test]
    fn a_shape_with_a_form_of_its_own_does_not_take_the_layouts_outline() {
        let place = xfrm(1000000, 1000000, 2000000, 1000000);
        let ph = "<p:ph type=\"body\" idx=\"7\"/>";
        let layout = slide("", "", &outlined(&place, RED_FILL, ph))
            .replace("p:sld ", "p:sldLayout ")
            .replace("</p:sld>", "</p:sldLayout>");
        let came = |form: &str| {
            let shape = format!(
                "<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"Flag\"/><p:cNvSpPr/><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr>{form}</p:spPr>\
                 <p:txBody><a:bodyPr/><a:p><a:r><a:t>Grace</a:t></a:r></a:p></p:txBody></p:sp>"
            );
            let deck = with_part(&one_slide(&shape), "ppt/slideLayouts/slideLayout1.xml", &layout);
            let read = read(&deck, "Deck.pptx", 300, &mut numbered_saver(), &on).unwrap();
            all_outlined(&read).len()
        };
        assert_eq!((came(""), came("<a:prstGeom prst=\"rect\"/>")), (1, 0));
    }

    #[test]
    fn a_line_comes_in_with_its_turns_dashes_and_arrowheads() {
        let line_of = |width: u32, flips: &str, form: &str, more: &str| {
            let place = xfrm(1000000, 1000000, 2000000, 1000000).replace("<a:xfrm>", &format!("<a:xfrm {flips}>"));
            let shape = format!(
                "<p:cxnSp><p:nvCxnSpPr><p:cNvPr id=\"4\" name=\"Line\"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr>{place}\
                 <a:prstGeom prst=\"{form}\"/><a:ln w=\"{width}\">{RED_FILL}{more}</a:ln></p:spPr></p:cxnSp>"
            );
            let read = read(&one_slide(&shape), "Deck.pptx", 300, &mut numbered_saver(), &on).unwrap();
            assert!(read.check.is_empty(), "{:?}", read.check);
            read.slides[0].objects.iter().find(|object| object.name == "Line").unwrap().clone()
        };
        let line = |flips: &str, form: &str, more: &str| line_of(25_400, flips, form, more);
        let red = Rgba::rgb(255, 0, 0);
        // A plain straight one is the thin box it always was, whichever end it starts at.
        let plain = line("", "straightConnector1", "");
        assert_eq!((plain.fill, plain.stroke, plain.outline.is_none()), (Some(red), None, true));
        let back = line("flipH=\"1\" flipV=\"1\"", "straightConnector1", "");
        assert_eq!((back.frame, back.rotation, back.fill), (plain.frame, plain.rotation, plain.fill));
        // How its corners are drawn, as the lines of many themes say, changes nothing: it has none.
        let sharp = line("", "straightConnector1", "<a:miter lim=\"800000\"/>");
        assert_eq!((sharp.frame, sharp.fill, sharp.outline.is_none()), (plain.frame, plain.fill, true));
        // With an arrowhead it points where it ends: down to the right, or the other way.
        let arrow = "<a:tailEnd type=\"triangle\"/>";
        let turned = |flips: &str| {
            let arrow = line(flips, "straightConnector1", arrow);
            assert!(arrow.outline.as_ref().unwrap().look().unwrap().end.is_some());
            assert_eq!((arrow.fill, arrow.stroke.unwrap().color), (None, red));
            f64::from(arrow.rotation).rem_euclid(360.0).round()
        };
        let four = ["", "flipH=\"1\"", "flipV=\"1\"", "flipH=\"1\" flipV=\"1\""].map(turned);
        assert_eq!(four, [27.0, 153.0, 333.0, 207.0]);
        // On a line of half the width it is as large as on one of 2 points; on a wider one it grows.
        let large = |width: u32| {
            let line = line_of(width, "", "straightConnector1", arrow);
            line.outline.unwrap().look().unwrap().end.unwrap().width * line.stroke.unwrap().width
        };
        assert!((large(12_700) - large(25_400)).abs() < 1e-3 && large(50_800) > large(25_400) * 1.9);
        let dashed = line("", "line", "<a:prstDash val=\"dash\"/>");
        assert_eq!(dashed.outline.unwrap().look().unwrap().dashes, [4.0, 3.0]);
        // One with turns stands in its own box, mirrored as the file says.
        let bent = line("flipV=\"1\"", "bentConnector3", arrow);
        let outline = bent.outline.unwrap();
        assert_eq!((outline.paths()[0].steps.len(), bent.flip_v, bent.rotation), (4, true, 0.0));
        // An older version draws the box it stands in: its line only, over nothing.
        assert_eq!((bent.fill, bent.gradient.is_none(), bent.stroke.unwrap().color), (None, true, red));
        assert!(outline.look().unwrap().end.is_some() && bent.frame.unwrap().h > 100.0);
    }

    #[test]
    fn a_shape_past_the_steps_of_a_deck_or_a_slide_is_marked_and_the_rest_comes_in() {
        const EACH: usize = 4 + PATH_STEPS;
        let named = ["a shape couldn't be drawn"];
        let of = |shapes: &str| {
            let slides: Vec<TestSlide> = (0..2).map(|_| (String::new(), slide("", "", shapes), vec![])).collect();
            frame(&slides, vec![])
        };
        let flag = outlined(&xfrm(0, 0, 900, 900), RED_FILL, "");
        let deck = of(&flag.repeat(50));
        let (all, held) = read_counted(&deck, MOST, &on);
        let all = all.unwrap();
        assert_eq!((all_outlined(&all).len(), held.steps, all.check.len()), (100, 100 * EACH, 0));
        let within = |steps: usize| read_counted(&deck, Amounts { steps, ..MOST }, &on).0.unwrap();
        assert!(within(100 * EACH).check.is_empty());
        let short = within(100 * EACH - 1);
        assert_eq!((all_outlined(&short).len(), short.slides.len()), (99, 2));
        assert_eq!(short.check, [(2, named.map(str::to_owned).to_vec())]);
        // One slide's own: the next slide has all of its room again.
        let words = text_shape("T", "", &xfrm(0, 0, 900, 900), "<a:p><a:r><a:t>Grace</a:t></a:r></a:p>");
        let room = MOST_SLIDE_STEPS / EACH;
        let read = read_counted(&of(&(flag.repeat(room + 5) + &words)), MOST, &on).0.unwrap();
        assert_eq!(all_outlined(&read).len(), 2 * room);
        assert_eq!(read.check.iter().map(|(slide, _)| *slide).collect::<Vec<_>>(), [1, 2]);
        assert!(read.slides.iter().all(|slide| text_of(slide.objects.last().unwrap()).0 == "Grace"));
    }

    /// A curve is drawn as many lines, so it counts as a whole step however short its numbers are.
    #[test]
    fn short_curves_count_as_whole_steps_and_short_lines_do_not() {
        use sp_model::OutlineStep::{Curve, Line, Move};
        let counted = |step: sp_model::OutlineStep| {
            let steps = std::iter::once(Move([0.0; 2])).chain(std::iter::repeat_n(step, 999)).collect();
            steps_of(
                &sp_model::Outline::new(vec![sp_model::OutlinePath { steps, fill: Default::default(), line: true }])
                    .unwrap(),
            )
        };
        assert_eq!(counted(Curve([0.0; 2], [1.0; 2], [0.0; 2])), PATH_STEPS + 1_000);
        assert_eq!(counted(Line([1.0; 2])), PATH_STEPS + 243);
    }

    /// Flow charts drawn of many short lines, as other programs write rounded boxes: 336 shapes of 60
    /// steps have room on one slide, and what a room is sent is no longer than it may be.
    #[test]
    fn a_slide_of_many_shapes_of_short_lines_comes_in_whole() {
        const SHAPES: usize = 336;
        let points: String = (0..58)
            .map(|n| {
                let turn = std::f64::consts::TAU * f64::from(n) / 58.0;
                let at = |v: f64| (47_123.0 * (1.0 + v)) as i64;
                format!("<a:lnTo><a:pt x=\"{}\" y=\"{}\"/></a:lnTo>", at(turn.cos()), at(turn.sin()))
            })
            .collect();
        let shape = |n: usize| {
            format!(
                "<p:sp><p:nvSpPr><p:cNvPr id=\"{}\" name=\"Box\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:custGeom>\
                 <a:pathLst><a:path w=\"94246\" h=\"94246\"><a:moveTo><a:pt x=\"94246\" y=\"47123\"/></a:moveTo>{points}<a:close/>\
                 </a:path></a:pathLst></a:custGeom>{RED_FILL}</p:spPr></p:sp>",
                n + 4,
                xfrm(1000 * n as i64, 0, 900_000, 900_000)
            )
        };
        let read = |shapes: usize| {
            let deck = one_slide(&(0..shapes).map(shape).collect::<String>());
            read_counted(&deck, MOST, &on).0.unwrap()
        };
        let whole = read(SHAPES);
        assert_eq!((all_outlined(&whole).len(), whole.check.len()), (SHAPES, 0));
        // Two of them in a row, as a room is sent them.
        let mut frame = crate::room::wire::tests::frame();
        let slide = std::sync::Arc::new(whole.slides[0].clone());
        (frame.slide, frame.next) = (Some(slide.clone()), Some(slide));
        let tee = crate::room::link::Tee::new().unwrap();
        tee.take(&crate::output::OutputMsg::Show(frame));
        let sent = tee.current().unwrap().text.clone();
        assert!(sent.len() <= crate::room::wire::MOST_TEXT_BYTES, "{}", sent.len());
        // There is still a most.
        assert_eq!(read(2 * SHAPES).check.len(), 1);
    }

    /// A deck of as many steps as one may have, each as long as one is written: it is saved as any
    /// song is, and opened again.
    #[test]
    fn a_deck_of_the_most_steps_is_saved_and_opened_again() {
        // (Points a thousand boxes away have the longest numbers.)
        let point = |n: usize| format!("<a:pt x=\"-{0}\" y=\"-{0}\"/>", 123_456_789 + n % 97);
        let curves = 3_493;
        let steps: String = (0..curves).map(|n| format!("<a:cubicBezTo>{0}{0}{0}</a:cubicBezTo>", point(n))).collect();
        let shape = format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"Leaf\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}\
             <a:custGeom><a:pathLst><a:path w=\"100000\" h=\"100000\"><a:moveTo>{}</a:moveTo>{steps}</a:path></a:pathLst></a:custGeom>\
             {RED_FILL}</p:spPr></p:sp>",
            xfrm(0, 0, 900, 900),
            point(0)
        );
        let words = format!("<a:p><a:r><a:t>{}</a:t></a:r></a:p>", "Благодать ".repeat(100));
        let once = one_slide(&(shape.repeat(2) + &text_shape("T", "", &xfrm(0, 0, 900, 900), &words)));
        // The same slide until the deck has no room for another.
        let shown = MOST.steps / (2 * curves);
        let ids: String = (0..shown).map(|n| format!("<p:sldId id=\"{}\" r:id=\"rId2\"/>", 256 + n)).collect();
        let many = with_part(
            &once,
            "ppt/presentation.xml",
            &format!(
                "<p:presentation {NS}><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx=\"12192000\" cy=\"6858000\"/></p:presentation>"
            ),
        );
        let (read, held) = read_counted(&many, MOST, &on);
        let read = read.unwrap();
        assert!(read.check.is_empty() && held.steps > MOST.steps - MOST_SLIDE_STEPS, "{held:?} {:?}", read.check);
        // Two such slides in a row, as a room is sent them.
        let mut frame = crate::room::wire::tests::frame();
        frame.slide = Some(std::sync::Arc::new(read.slides[0].clone()));
        frame.next = Some(std::sync::Arc::new(read.slides[1].clone()));
        let tee = crate::room::link::Tee::new().unwrap();
        tee.take(&crate::output::OutputMsg::Show(frame));
        let sent = tee.current().unwrap().text.clone();
        assert!(sent.len() > 900_000 && sent.len() <= crate::room::wire::MOST_TEXT_BYTES, "{}", sent.len());
        assert!(crate::room::wire::RoomMsg::parse(&sent).is_ok());
        let song = crate::deck::presentation("Deck".to_owned(), read.slides);
        let folder = crate::test_folder::folder().join(format!("sp-most-steps-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("Deck.json");
        std::fs::write(&file, sp_model::to_library_json(&song)).unwrap();
        let size = std::fs::metadata(&file).unwrap().len();
        assert!((9_000_000..11_000_000).contains(&size), "{size}: with room left for the deck's words");
        let ((text, _), ()) =
            crate::load::read_library_text(&file, |_| ()).unwrap_or_else(|_| panic!("it isn't opened"));
        assert_eq!(sp_model::from_json(&text).unwrap(), song);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_formulas_of_an_outline_are_counted_as_work() {
        let place = xfrm(0, 0, 900, 900);
        let again = |formulas: usize| {
            let list =
                format!("<a:custGeom><a:gdLst>{}</a:gdLst>", "<a:gd name=\"a\" fmla=\"val 1\"/>".repeat(formulas));
            let shape = outlined(&place, RED_FILL, "").replace("<a:custGeom>", &list);
            read_counted(&one_slide(&shape), MOST, &on).1.again
        };
        assert_eq!(again(200) - again(100), 100 * (1 + FORMULA_NODES));
    }

    /// A rounded box's corners are the file's, through our own setting; what can't be drawn as the
    /// file has it is marked.
    #[test]
    fn named_shapes_we_have_ourselves_take_the_files_numbers() {
        let come = |form: &str, values: &str, (w, h): (i64, i64)| {
            let shape = format!(
                "<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"Flag\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}\
                 <a:prstGeom prst=\"{form}\"><a:avLst>{values}</a:avLst></a:prstGeom>{RED_FILL}</p:spPr></p:sp>",
                xfrm(1000000, 1000000, w, h)
            );
            let read = read_counted(&one_slide(&shape), MOST, &on).0.unwrap();
            let flag = read.slides[0].objects.iter().find(|object| object.name == "Flag").cloned();
            assert_eq!(flag.is_none(), !read.check.is_empty(), "{form} {values}");
            flag.map(|flag| {
                assert!(flag.outline.is_none() && flag.fill == Some(Rgba::rgb(255, 0, 0)));
                let ObjectKind::Shape { shape, corner } = flag.kind else { panic!("{form}") };
                (shape, corner)
            })
        };
        let adj = |name: &str, value: &str| format!("<a:gd name=\"{name}\" fmla=\"val {value}\"/>");
        for size in [(3_000_000, 1_000_000), (1_000_000, 3_000_000)] {
            let corner = |value: &str| come("roundRect", &adj("adj", value), size).unwrap();
            // Half the shorter side is a pill, lying or standing.
            assert_eq!(corner("50000"), (Shape::RoundedRect, Some(0.5)));
            assert_eq!(corner("99999999"), (Shape::RoundedRect, Some(0.5)));
            assert_eq!(corner("10000"), (Shape::RoundedRect, Some(0.1)));
            assert_eq!(corner("0"), (Shape::RoundedRect, Some(0.0)));
            assert_eq!(corner("nan"), (Shape::RoundedRect, Some(0.166_67)));
            assert_eq!(come("roundRect", "", size), Some((Shape::RoundedRect, Some(0.166_67))));
        }
        let square = (2_000_000, 2_000_000);
        assert_eq!(come("triangle", "", square), Some((Shape::Triangle, None)));
        assert_eq!(come("triangle", &adj("adj", "50000"), square), Some((Shape::Triangle, None)));
    }

    /// The named shapes we have an outline for, as they stand, turned and mirrored.
    #[test]
    fn named_shapes_are_drawn_turned_and_mirrored() {
        let set = |values: &[(&str, i64)]| -> String {
            values.iter().map(|(name, value)| format!("<a:gd fmla=\"val {value}\" name=\"{name}\"/>")).collect()
        };
        let gear = [("adj1", 9476), ("adj2", 684_307), ("adj3", 7_667_577), ("adj4", 2_502_551), ("adj5", 11_055)];
        for (form, values) in [
            ("hexagon", String::new()),
            ("octagon", set(&[("adj", 40_000)])),
            ("rightArrow", set(&[("adj1", 60_000)])),
            ("pentagon", String::new()),
            ("triangle", set(&[("adj", 100_000)])),
            ("leftRightArrow", String::new()),
            ("star5", String::new()),
            ("star5", set(&[("adj", 11_728), ("hf", 105_146), ("vf", 110_557)])),
            ("downArrow", String::new()),
            ("donut", set(&[("adj", 1853)])),
            ("pie", set(&[("adj1", 10_792_838), ("adj2", 16_200_000)])),
            ("round2SameRect", set(&[("adj1", 50_000), ("adj2", 0)])),
            ("circularArrow", set(&gear)),
        ] {
            let come = |more: &str| {
                let place = xfrm(1000000, 1000000, 2000000, 2000000).replace("<a:xfrm>", &format!("<a:xfrm {more}>"));
                let shape = format!(
                    "<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"Flag\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{place}\
                     <a:prstGeom prst=\"{form}\"><a:avLst>{values}</a:avLst></a:prstGeom>{RED_FILL}</p:spPr></p:sp>"
                );
                let read = read_counted(&one_slide(&shape), MOST, &on).0.unwrap();
                assert!(read.check.is_empty(), "{form}: {:?}", read.check);
                let [flag] = all_outlined(&read)[..] else { panic!("{form}") };
                flag.clone()
            };
            let (plain, turned, mirrored) = (come(""), come("rot=\"5400000\""), come("flipH=\"1\""));
            assert_eq!((plain.rotation, plain.flip_h, plain.fill), (0.0, false, Some(Rgba::rgb(255, 0, 0))), "{form}");
            assert_eq!((turned.rotation, turned.flip_h, &turned.outline), (90.0, false, &plain.outline), "{form}");
            assert_eq!((mirrored.rotation, mirrored.flip_h, &mirrored.outline), (0.0, true, &plain.outline), "{form}");
        }
    }

    /// Formulas count in the shape's own units, whatever size a group shows it at.
    #[test]
    fn an_outline_in_a_group_is_worked_out_at_its_own_size() {
        let path = "<a:moveTo><a:pt x=\"l\" y=\"t\"/></a:moveTo><a:lnTo><a:pt x=\"900\" y=\"t\"/></a:lnTo>\
                    <a:lnTo><a:pt x=\"l\" y=\"b\"/></a:lnTo>";
        let shape = outlined(&xfrm(0, 0, 1800, 900), RED_FILL, "");
        let (before, rest) = shape.split_once("<a:path w=").unwrap();
        let shape = format!("{before}<a:path>{path}{}", &rest[rest.find("<a:close/>").unwrap()..]);
        let group = format!(
            "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"9\" name=\"Group\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr>\
             <a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"3600000\" cy=\"900000\"/><a:chOff x=\"0\" y=\"0\"/>\
             <a:chExt cx=\"1800\" cy=\"900\"/></a:xfrm></p:grpSpPr>{shape}</p:grpSp>"
        );
        let read = read_counted(&one_slide(&group), MOST, &on).0.unwrap();
        let [flag] = all_outlined(&read)[..] else { panic!("one shape") };
        let steps = &flag.outline.as_ref().unwrap().paths()[0].steps;
        assert_eq!(steps[1], sp_model::OutlineStep::Line([0.5, 0.0]), "halfway along the shape's own 1800");
    }

    /// The form and the words of a shape, and what is named of its slide.
    #[test]
    fn a_shapes_own_form_counts_and_one_not_drawn_is_named_when_it_is_seen() {
        let place = xfrm(1000000, 1000000, 2000000, 1000000);
        let ph = "<p:ph type=\"body\" idx=\"7\"/>";
        let shape = |more: &str, form: &str, look: &str| {
            format!(
                "<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"Flag\"/><p:cNvSpPr/><p:nvPr>{more}</p:nvPr></p:nvSpPr><p:spPr>{place}{form}{look}</p:spPr>\
                 <p:txBody><a:bodyPr/><a:p><a:r><a:t>Grace</a:t></a:r></a:p></p:txBody></p:sp>"
            )
        };
        // The layout's is an ellipse; the shape's own outline is just its box.
        let whole = "<a:custGeom><a:pathLst><a:path w=\"4\" h=\"2\"><a:moveTo><a:pt x=\"0\" y=\"0\"/></a:moveTo>\
                     <a:lnTo><a:pt x=\"4\" y=\"0\"/></a:lnTo><a:lnTo><a:pt x=\"4\" y=\"2\"/></a:lnTo>\
                     <a:lnTo><a:pt x=\"0\" y=\"2\"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>";
        let layout = slide("", "", &shape(ph, "<a:prstGeom prst=\"ellipse\"/>", ""))
            .replace("p:sld ", "p:sldLayout ")
            .replace("</p:sld>", "</p:sldLayout>");
        let came = |form: &str| {
            let deck = with_part(&one_slide(&shape(ph, form, RED_FILL)), "ppt/slideLayouts/slideLayout1.xml", &layout);
            let read = read_counted(&deck, MOST, &on).0.unwrap();
            assert!(read.check.is_empty(), "{:?}", read.check);
            read.slides[0]
                .objects
                .iter()
                .filter(|o| matches!(o.kind, ObjectKind::Shape { shape: Shape::Ellipse, .. }))
                .count()
        };
        assert_eq!((came(""), came(whole)), (1, 0));
        // A placeholder of a form that isn't drawn: seen by its fill, or not at all.
        let named = ["a shape couldn't be drawn"];
        let broken = "<a:custGeom><a:pathLst><a:path><a:moveTo><a:pt x=\"nobody\" y=\"0\"/></a:moveTo></a:path></a:pathLst></a:custGeom>";
        for form in ["<a:prstGeom prst=\"swooshArrow\"/>", broken] {
            assert_eq!(check_of(&one_slide(&shape(ph, form, RED_FILL))), named, "{form}");
            let read = read_counted(&one_slide(&shape(ph, form, "<a:noFill/>")), MOST, &on).0.unwrap();
            assert!(read.check.is_empty(), "{form}: {:?}", read.check);
        }
    }

    /// What the look of a shape gives reaches one with an outline of its own, once.
    #[test]
    fn an_outline_of_its_own_has_the_shapes_gradient_line_and_shadow() {
        let cast = |more: &str| {
            format!(
                "<a:effectLst><a:outerShdw dist=\"25400\" dir=\"2700000\" {more}><a:srgbClr val=\"000000\"/></a:outerShdw></a:effectLst>"
            )
        };
        let gradient = "<a:gradFill><a:gsLst><a:gs pos=\"0\"><a:srgbClr val=\"FF0000\"/></a:gs><a:gs pos=\"100000\"><a:srgbClr val=\"0000FF\"/></a:gs></a:gsLst></a:gradFill>";
        let line = format!("<a:ln w=\"25400\">{RED_FILL}</a:ln>");
        let place = xfrm(1000000, 1000000, 2000000, 1000000);
        let theirs = |shape: &str| {
            let read = read_counted(&one_slide(shape), MOST, &on).0.unwrap();
            assert!(read.check.is_empty(), "{:?}", read.check);
            read.slides[0].objects[1..].to_vec()
        };
        let named = |form: &str, look: &str| {
            let shape = outlined(&place, look, "");
            let (start, end) = (shape.find("<a:custGeom>").unwrap(), shape.find("</a:custGeom>").unwrap());
            format!("{}<a:prstGeom prst=\"{form}\"/>{}", &shape[..start], &shape[end + "</a:custGeom>".len()..])
        };
        let look = format!("{gradient}{line}{}", cast(""));
        for shape in [outlined(&place, &look, ""), named("hexagon", &look)] {
            let [flag] = &theirs(&shape)[..] else { panic!("one shape") };
            assert!(flag.outline.is_some() && flag.stroke.is_some());
            assert_eq!(flag.gradient.as_ref().unwrap().to, Rgba::rgb(0, 0, 255));
            assert_eq!(flag.shadow.map(|cast| (cast.angle, cast.opacity)), Some((315.0, 1.0)));
        }
        // Without a fill a box casts none, as ours would be the whole box's; an outline casts its line's.
        let hollow = format!("<a:noFill/>{line}{}", cast(""));
        assert!(theirs(&named("rect", &hollow))[0].shadow.is_none());
        assert!(theirs(&named("hexagon", &hollow))[0].shadow.is_some());
        let only_line = outlined(&place, &format!("{RED_FILL}{line}{}", cast("")), "");
        let only_line = &theirs(&only_line.replace("<a:path ", "<a:path fill=\"none\" "))[0];
        assert!(only_line.fill.is_none() && only_line.shadow.is_some());
        // Beneath words the shape casts it, and its words don't cast another.
        let body = "<p:txBody><a:bodyPr/><a:p><a:r><a:t>Grace</a:t></a:r></a:p></p:txBody></p:sp>";
        let [flag, words] = &theirs(&named("hexagon", &look).replace("</p:sp>", body))[..] else { panic!("two") };
        assert!(flag.shadow.is_some() && words.shadow.is_none());
        assert_ne!(text_of(words).1.shadow, Some(true));
        // One that stays does so on an outline turned and mirrored.
        let turned = place.replace("<a:xfrm>", "<a:xfrm rot=\"5400000\" flipH=\"1\">");
        let still = outlined(&turned, &format!("{RED_FILL}{}", cast("rotWithShape=\"0\"")), "");
        assert_eq!(theirs(&still)[0].shadow.unwrap().angle, 135.0);
    }

    /// A line of the theme's width has ends to match, and casts its shadow as the shape would.
    #[test]
    fn a_line_with_ends_has_the_themes_width_and_its_shadow_falls_as_the_file_says() {
        let line_with = |end: &str, alpha: u32, form: &str, turns: &str, more: &str, idx: u32| {
            let place = xfrm(1000000, 1000000, 1000000, 1000000).replace("<a:xfrm>", &format!("<a:xfrm {turns}>"));
            let shape = format!(
                "<p:cxnSp><p:nvCxnSpPr><p:cNvPr id=\"4\" name=\"Line\"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr>{place}\
                 <a:prstGeom prst=\"{form}\"/><a:ln>{end}</a:ln>\
                 <a:effectLst><a:outerShdw dist=\"25400\" dir=\"5400000\" {more}><a:srgbClr val=\"000000\"/></a:outerShdw></a:effectLst></p:spPr>\
                 <p:style><a:lnRef idx=\"{idx}\"><a:srgbClr val=\"00FF00\"><a:alpha val=\"{alpha}\"/></a:srgbClr></a:lnRef></p:style></p:cxnSp>"
            );
            let deck = one_slide(&shape);
            let theme = unzip_all(&deck).into_iter().find(|(name, _)| name == "ppt/theme/theme1.xml").unwrap().1;
            let theme = String::from_utf8(theme).unwrap().replace(
                "<a:fmtScheme name=\"x\">",
                "<a:fmtScheme name=\"x\"><a:lnStyleLst><a:ln w=\"12700\"/><a:ln w=\"50800\"/></a:lnStyleLst>",
            );
            let read = read_counted(&with_part(&deck, "ppt/theme/theme1.xml", &theme), MOST, &on).0.unwrap();
            read.slides[0].objects.iter().find(|object| object.name == "Line").unwrap().clone()
        };
        let arrow = "<a:tailEnd type=\"triangle\"/>";
        let line = |form: &str, turns: &str, more: &str, idx: u32| line_with(arrow, 100_000, form, turns, more, idx);
        let sizes = |idx: u32| {
            let line = line("straightConnector1", "", "", idx);
            let end = line.outline.unwrap().look().unwrap().end.unwrap();
            (line.stroke.unwrap().width, end.width)
        };
        let ((thin, thin_end), (wide, wide_end)) = (sizes(1), sizes(2));
        assert!((wide / thin - 4.0).abs() < 0.01 && (thin_end / wide_end - 2.0).abs() < 0.01, "{thin_end} {wide_end}");
        // Straight down on the slide, whichever way the line runs: ours is turned with its line.
        let falls = |form: &str, turns: &str, more: &str| {
            // ("line": a plain one, which is a thin box.)
            let line = line_with(if form == "line" { "" } else { arrow }, 100_000, form, turns, more, 1);
            assert_eq!(line.outline.is_none(), form == "line");
            let fall = line.shadow.unwrap().angle;
            let fall = if line.flip_v { -fall } else { fall };
            let fall = if line.flip_h { 180.0 - fall } else { fall };
            (fall - line.rotation).rem_euclid(360.0).round() % 360.0
        };
        for form in ["straightConnector1", "bentConnector3", "line"] {
            for still in ["", "rotWithShape=\"0\""] {
                assert_eq!(falls(form, "", still), 270.0, "{form}");
                assert_eq!(falls(form, "flipH=\"1\"", still), 270.0, "{form}");
            }
            // Turned and mirrored with the shape, or not.
            assert_eq!(falls(form, "rot=\"5400000\"", ""), 180.0, "{form}");
            assert_eq!(falls(form, "flipV=\"1\"", ""), 90.0, "{form}");
            assert_eq!(falls(form, "rot=\"5400000\" flipV=\"1\"", "rotWithShape=\"0\""), 270.0, "{form}");
        }
        // No stronger than the line is solid.
        for (end, form) in [("", "line"), (arrow, "line"), (arrow, "bentConnector3")] {
            let strength = |alpha: u32| line_with(end, alpha, form, "", "", 1).shadow.map(|cast| cast.opacity);
            assert!((strength(100_000).unwrap() - 1.0).abs() < 0.01 && (strength(50_000).unwrap() - 0.5).abs() < 0.01);
            assert_eq!(strength(0), None);
        }
    }

    #[test]
    fn a_line_written_as_a_shape_is_a_line() {
        let place = xfrm(1000000, 1000000, 2000000, 1000000);
        let line = format!("<a:ln w=\"25400\">{RED_FILL}<a:tailEnd type=\"triangle\"/></a:ln>");
        let of = |kind: &str, nv: &str, form: &str, words: &str| {
            let shape = format!(
                "<p:{kind}><p:nv{nv}><p:cNvPr id=\"4\" name=\"Line\"/><p:cNv{nv}/><p:nvPr/></p:nv{nv}><p:spPr>{place}\
                 <a:prstGeom prst=\"{form}\"/>{line}</p:spPr>{words}</p:{kind}>"
            );
            let read = read_counted(&one_slide(&shape), MOST, &on).0.unwrap();
            assert_eq!(read.check.is_empty(), !words.contains("Grace"), "{form}: {:?}", read.check);
            let line = read.slides[0].objects.iter().find(|object| object.name == "Line").unwrap().clone();
            (line.frame, line.rotation, line.outline, line.stroke, line.fill)
        };
        let empty = "<p:txBody><a:bodyPr/><a:p><a:endParaRPr/></a:p></p:txBody>";
        for form in ["line", "straightConnector1", "bentConnector3", "curvedConnector3"] {
            let connector = of("cxnSp", "CxnSpPr", form, "");
            assert!(connector.2.is_some(), "{form}");
            assert_eq!(of("sp", "SpPr", form, ""), connector, "{form}");
            assert_eq!(of("sp", "SpPr", form, empty), connector, "{form}");
        }
        // With words it is a shape, and named.
        of("sp", "SpPr", "line", "<p:txBody><a:bodyPr/><a:p><a:r><a:t>Grace</a:t></a:r></a:p></p:txBody>");
    }

    #[test]
    fn a_layout_that_cannot_be_read_leaves_the_master_and_the_theme() {
        let shape = text_shape("T", "<p:ph type=\"title\"/>", "", "<a:p><a:r><a:t>Grace</a:t></a:r></a:p>");
        let deck = with_part(&one_slide(&shape), "ppt/slideLayouts/slideLayout1.xml", "<p:sldLayout");
        let read = read(&deck, "Deck.pptx", 300, &mut numbered_saver(), &on).unwrap();
        let (words, title) = text_of(&read.slides[0].objects[1]);
        assert_eq!((words, title.font_family.as_deref()), ("Grace", Some("Georgia")));
    }

    #[test]
    fn a_deck_that_does_not_come_in_takes_away_its_own_pictures_only() {
        let folder = crate::test_folder::folder().join(format!("softpresenter-pptx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("church.png"), b"the church's own").unwrap();
        let there = || std::fs::read_dir(&folder).unwrap().count();
        // Stopped once a picture of it is in the folder.
        let refused = crate::deck::read_pptx(&sample(), "Deck.pptx", &folder, &|| there() > 1).unwrap_err();
        assert_eq!(refused, "Stopped: nothing came in from Deck.pptx.");
        assert_eq!(there(), 1);
        assert_eq!(std::fs::read(folder.join("church.png")).unwrap(), b"the church's own");
        // Not stopped, its picture stays.
        assert!(crate::deck::read_pptx(&sample(), "Deck.pptx", &folder, &on).is_ok());
        assert_eq!(there(), 2);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_deck_says_how_many_slides_it_has_when_not_all_are_read() {
        let once = one_slide("");
        for all in [300, 301] {
            let ids: String = (0..all).map(|n| format!("<p:sldId id=\"{}\" r:id=\"rId2\"/>", 256 + n)).collect();
            let body = format!("<p:presentation {NS}><p:sldIdLst>{ids}</p:sldIdLst></p:presentation>");
            let deck = with_part(&once, "ppt/presentation.xml", &body);
            let read = read(&deck, "Year.pptx", 300, &mut numbered_saver(), &on).unwrap();
            assert_eq!((read.slides.len(), read.all), (300, all));
        }
    }

    #[test]
    fn a_deck_at_a_limit_comes_in_and_one_past_it_is_refused_whole() {
        let (read, held) = read_counted(&sample(), MOST, &on);
        assert_eq!(read.unwrap().slides.len(), 5);
        let (read, _) = read_counted(&sample(), held, &on);
        assert_eq!(read.unwrap().slides.len(), 5, "as much as is allowed: {held:?}");
        type Amount = fn(&mut Amounts) -> &mut usize;
        let amounts: [(&str, Amount); 7] = [
            ("nodes", |now| &mut now.nodes),
            ("kept", |now| &mut now.kept),
            ("again", |now| &mut now.again),
            ("shapes", |now| &mut now.shapes),
            ("objects", |now| &mut now.objects),
            ("runs", |now| &mut now.runs),
            ("text", |now| &mut now.text),
        ];
        for (name, amount) in amounts {
            let mut most = held;
            *amount(&mut most) -= 1;
            assert_eq!(read_counted(&sample(), most, &on).0.unwrap_err(), TOO_MUCH, "one too many: {name}");
        }
    }

    #[test]
    fn pictures_cut_in_many_ways_are_counted() {
        let pictures: String = (1..=4)
            .map(|n| {
                format!(
                    "<p:pic><p:nvPicPr><p:cNvPr id=\"6\" name=\"P\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill>\
                     <a:blip r:embed=\"rId2\"/><a:srcRect l=\"{}\"/></p:blipFill><p:spPr>{}</p:spPr></p:pic>",
                    (n % 3 + 1) * 1000,
                    xfrm(0, 0, 100, 100)
                )
            })
            .collect();
        let links = vec![("rId2", "image", "../media/image1.png")];
        let deck = frame(
            &[(String::new(), slide("", "", &pictures), links)],
            vec![("ppt/media/image1.png".to_owned(), picture_bytes())],
        );
        let (read, held) = read_counted(&deck, MOST, &on);
        assert_eq!(read.unwrap().slides[0].objects.len(), 5);
        assert_eq!(held.cut, 3, "one cut twice the same way is kept once");
        assert_eq!((held.unpacked, held.cut_size), (3, 6), "unpacked for each part, and each part's file");
        for most in [Amounts { cut: 2, ..MOST }, Amounts { unpacked: 2, ..MOST }, Amounts { cut_size: 5, ..MOST }] {
            assert_eq!(read_counted(&deck, most, &on).0.unwrap_err(), TOO_MUCH, "{most:?}");
        }
    }

    #[test]
    fn a_placeholder_finds_the_same_shape_as_by_looking_through_them_in_order() {
        let kinds = ["title", "ctrTitle", "body", "obj", "pic", "dt", "ftr", "sldNum"];
        let ids = [None, Some("0"), Some("1"), Some("2"), Some("13")];
        let written = |kind: &str, idx: Option<&str>| {
            // (A placeholder of no kind said is an "obj".)
            let kind = if kind == "obj" { String::new() } else { format!(" type=\"{kind}\"") };
            let idx = idx.map_or_else(String::new, |idx| format!(" idx=\"{idx}\""));
            text_shape("P", &format!("<p:ph{kind}{idx}/>"), "", "")
        };
        // Trees with a different part of the kinds and numbers each, several alike among them.
        for step in 1..=11_usize {
            let shapes: String = (0..24_usize)
                .map(|n| written(kinds[(n * step + step / 3) % kinds.len()], ids[(n * step / 2 + n) % ids.len()]))
                .collect();
            let xml = slide("", "", &shapes);
            let document = Rc::new(parse(&xml).unwrap());
            let base = Base::of(document.clone(), Rels::new(), false);
            let all: Vec<(NodeId, PlaceholderKey)> = tree_of(&document)
                .unwrap()
                .children()
                .filter_map(|shape| Some((shape.id(), placeholder_of(shape)?)))
                .collect();
            for kind in kinds {
                for idx in ids {
                    let key = PlaceholderKey { kind: kind.to_owned(), idx: idx.map(str::to_owned) };
                    let first = |fits: &dyn Fn(&PlaceholderKey) -> bool| {
                        all.iter().find(|(_, other)| fits(other)).map(|(id, _)| *id)
                    };
                    let same_kind =
                        |other: &PlaceholderKey| other.kind == key.kind || is_title(&key.kind) && is_title(&other.kind);
                    let layout = first(&|other| key.idx.is_some() && key.idx == other.idx && idx != Some("0"))
                        .or_else(|| first(&|other| same_kind(other) && other.idx == key.idx))
                        .or_else(|| first(&same_kind));
                    assert_eq!(base.placeholders.in_layout(&key), layout, "{kind} {idx:?}, step {step}");
                    let master = match kind {
                        "title" | "ctrTitle" => first(&|other| is_title(&other.kind)),
                        "dt" | "ftr" | "sldNum" => first(&|other| other.kind == kind),
                        _ => first(&|other| other.kind == "body"),
                    };
                    assert_eq!(base.placeholders.in_master(&key), master, "{kind} {idx:?}, step {step}");
                }
            }
        }
    }

    #[test]
    fn thousands_of_placeholders_are_each_looked_at_a_few_times_only() {
        const MANY: usize = 3_000;
        let ph = |n: usize| format!("<p:ph type=\"body\" idx=\"{}\"/>", n + 10);
        let laid: String =
            (0..MANY).map(|n| text_shape("L", &ph(n), &xfrm(n as i64 * 100, 0, 5000, 5000), "")).collect();
        let shown: String = (0..MANY)
            .rev()
            .map(|n| text_shape("S", &ph(n), "", &format!("<a:p><a:r><a:t>{n}</a:t></a:r></a:p>")))
            .collect();
        let layout = slide("", "", &laid).replace("p:sld ", "p:sldLayout ").replace("</p:sld>", "</p:sldLayout>");
        let deck = with_part(&one_slide(&shown), "ppt/slideLayouts/slideLayout1.xml", &layout);
        ASKED.with(|asked| asked.set(0));
        let (read, held) = read_counted(&deck, MOST, &on);
        let slides = read.unwrap().slides;
        let objects = &slides[0].objects[1..];
        assert_eq!(objects.len(), MANY);
        for object in objects {
            let place: f64 = text_of(object).0.parse::<f64>().unwrap() * 100.0 * 1920.0 / 9144000.0;
            assert!((f64::from(object.frame.unwrap().x) - place).abs() < 0.01, "each in its own place");
        }
        let asked = ASKED.with(Cell::get);
        assert!(asked < 3 * MANY, "each placeholder is looked at once in the layout and once on the slide: {asked}");
        assert!(held.again < 100 * MANY, "{held:?}");
    }

    #[test]
    fn the_look_most_letters_have_is_found_among_thousands() {
        let run = |size: usize, text: &str| format!("<a:r><a:rPr sz=\"{size}\"/><a:t>{text}</a:t></a:r>");
        let size_of = |runs: &str| {
            let deck = one_slide(&text_shape("T", "", &xfrm(0, 0, 900, 900), &format!("<a:p>{runs}</a:p>")));
            let read = read(&deck, "Deck.pptx", 300, &mut numbered_saver(), &on).unwrap();
            let size = text_of(&read.slides[0].objects[1]).1.size.unwrap();
            (f64::from(size) / (12700.0 * 1920.0 / 9144000.0) * 100.0).round() as usize
        };
        // Alike in number: the look that comes last. Else the one with most letters, wherever.
        assert_eq!(size_of(&format!("{}{}", run(2000, "ab"), run(3000, "cd"))), 3000);
        assert_eq!(size_of(&format!("{}{}{}", run(2000, "ab"), run(3000, "cd"), run(2000, "e"))), 2000);
        let many: String = (0..5_000).map(|n| run(1000 + n, "a")).collect();
        assert_eq!(size_of(&format!("{many}{}", run(1234, "b"))), 1234);
    }

    #[test]
    fn stopping_ends_the_reading_within_a_slide_and_nothing_comes_in() {
        let shapes = text_shape("T", "", &xfrm(0, 0, 900, 900), "<a:p><a:r><a:t>a</a:t></a:r></a:p>").repeat(1_000);
        let deck = one_slide(&shapes);
        let asked = Cell::new(0);
        let (read, whole) = read_counted(&deck, MOST, &|| {
            asked.set(asked.get() + 1);
            false
        });
        assert!(read.is_ok());
        let half = asked.get() / 2;
        asked.set(0);
        let (stopped, held) = read_counted(&deck, MOST, &|| {
            asked.set(asked.get() + 1);
            asked.get() > half
        });
        assert_eq!(stopped.unwrap_err(), "Stopped: nothing came in from Deck.pptx.");
        assert_eq!(asked.get(), half + 1, "it ends the first time it is told to");
        assert!(held.shapes > 0 && held.shapes < whole.shapes, "in the middle of the slide: {held:?}");
        // Told to stop before it began.
        assert!(read_counted(&deck, MOST, &|| true).0.is_err());
    }

    /// Testing aid: `SP_TEST_PPTX=<file>` prints what a deck comes to, slide by slide.
    #[test]
    #[ignore = "reads the deck SP_TEST_PPTX names and prints what it came to"]
    fn describe_a_deck() {
        let Some(file) = std::env::var_os("SP_TEST_PPTX") else { return };
        let bytes = std::fs::read(file).unwrap();
        let started = std::time::Instant::now();
        let read = read(&bytes, "Deck.pptx", 300, &mut numbered_saver(), &on).unwrap();
        eprintln!("{} slides in {} ms", read.slides.len(), started.elapsed().as_millis());
        for (at, slide) in read.slides.iter().enumerate() {
            let parts: Vec<String> = slide
                .objects
                .iter()
                .map(|o| match &o.kind {
                    ObjectKind::Text { text, style, .. } => format!(
                        "text {:?} {}pt {} {:?}",
                        text.chars().take(24).collect::<String>(),
                        style.size.unwrap_or(0.0) / 2.667,
                        style.font_family.clone().unwrap_or_default(),
                        style.fill
                    ),
                    ObjectKind::Image { .. } => {
                        format!("image {:?}", o.frame.map(|f| (f.x as i32, f.y as i32, f.w as i32, f.h as i32)))
                    }
                    ObjectKind::Shape { shape, .. } => format!("shape {shape:?}"),
                    _ => "other".to_owned(),
                })
                .collect();
            let check =
                read.check.iter().find(|(n, _)| *n == at + 1).map(|(_, why)| why.join("; ")).unwrap_or_default();
            eprintln!(
                "{:>2} {}{} | {} || {check}",
                at + 1,
                if slide.enabled { "" } else { "(hidden) " },
                slide.notes.as_deref().map_or("", |_| "(notes) "),
                parts.join(" ; ")
            );
        }
    }
}
