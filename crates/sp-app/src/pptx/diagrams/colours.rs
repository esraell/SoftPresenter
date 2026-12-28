// How a list of colours is spread over the shapes of one part (`spread`) follows LibreOffice's
// `DiagramColor::getColorByIndex` in oox/source/drawingml/diagram/diagram.cxx, which is under the
// Mozilla Public License, v. 2.0 (http://mozilla.org/MPL/2.0/). See NOTICE.md.

//! The colours a diagram gives each of its parts, and which letters can be read on one.

use super::*;

/// How the colours of a list go over the shapes they are for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spread {
    /// The first on the first shape, the last on the last, and those between them between.
    Span,
    /// To the end and back again.
    Cycle,
    /// One each, and from the start again.
    Repeat,
}

/// A list of colours of a part.
#[derive(Clone, Debug)]
struct Shades {
    colours: Vec<Rgba>,
    spread: Spread,
}

impl Shades {
    fn read(list: Option<Node>, colours: &Colours) -> Option<Shades> {
        let list = list?;
        let spread = match list.attribute("meth") {
            Some("repeat") => Spread::Repeat,
            Some("cycle") => Spread::Cycle,
            _ => Spread::Span,
        };
        let colours: Vec<Rgba> = list.children().filter(Node::is_element).filter_map(|c| colours.of(c)).collect();
        (!colours.is_empty()).then_some(Shades { colours, spread })
    }

    /// The colour of shape `nth` of `count`.
    fn of(&self, nth: usize, count: usize) -> Rgba {
        let colours = &self.colours;
        let last = colours.len() - 1;
        let shapes = if self.spread == Spread::Span { 2 } else { 1 };
        if self.spread == Spread::Repeat || last == 0 || count < shapes {
            return colours[nth % colours.len()];
        }
        let nth = nth.min(count - 1) as f64;
        let at = if self.spread == Spread::Span {
            nth * last as f64 / (count - 1) as f64
        } else {
            let walked = nth * 2.0 * last as f64 / count as f64;
            walked.min(2.0 * last as f64 - walked)
        };
        let first = (at as usize).min(last - 1);
        let (from, to, part) = (colours[first], colours[first + 1], at - first as f64);
        if part == 0.0 {
            return from;
        }
        // (Between two hues it goes the way that doesn't pass red, whichever is shorter.)
        let ((h1, s1, l1), (h2, s2, l2)) = (to_hsl(from), to_hsl(to));
        let between = |a: f64, b: f64| a + (b - a) * part;
        let clear = between(f64::from(from.a), f64::from(to.a)).round() as u8;
        from_hsl(between(h1, h2), between(s1, s2), between(l1, l2), clear)
    }
}

/// The colours of a diagram's parts, by the part's name.
#[derive(Debug, Default)]
pub(super) struct PartColours {
    parts: HashMap<String, [Option<Shades>; 3]>,
}

impl PartColours {
    pub(super) fn read(document: Option<&Document>, colours: &Colours) -> PartColours {
        let parts = document.into_iter().flat_map(|document| children(document.root_element(), "styleLbl"));
        let read = parts.filter_map(|part| {
            let of = |list| Shades::read(child(part, list), colours);
            Some((part.attribute("name")?.to_owned(), ["fillClrLst", "linClrLst", "txFillClrLst"].map(of)))
        });
        PartColours { parts: read.collect() }
    }

    fn of(&self, list: usize, part: &str, nth: usize, count: usize) -> Option<Rgba> {
        Some(self.parts.get(part)?[list].as_ref()?.of(nth, count))
    }

    /// The fill of a part's shape `nth` of `count`, its line and its words.
    pub(super) fn fill(&self, part: &str, nth: usize, count: usize) -> Option<Rgba> {
        self.of(0, part, nth, count)
    }

    pub(super) fn line(&self, part: &str, nth: usize, count: usize) -> Option<Rgba> {
        self.of(1, part, nth, count)
    }

    pub(super) fn words(&self, part: &str, nth: usize, count: usize) -> Option<Rgba> {
        self.of(2, part, nth, count)
    }
}

/// How a colour looks over another, when it lets that through.
pub(super) fn over(colour: Rgba, under: Rgba) -> Rgba {
    let part = f64::from(colour.a) / 255.0;
    let mix = |top: u8, below: u8| (f64::from(top) * part + f64::from(below) * (1.0 - part)).round() as u8;
    Rgba::rgb(mix(colour.r, under.r), mix(colour.g, under.g), mix(colour.b, under.b))
}

/// How far apart two colours are in lightness: 1 for the same, 21 for black and white.
pub(super) fn contrast(a: Rgba, b: Rgba) -> f64 {
    let light = |c: Rgba| 0.2126 * to_light(c.r) + 0.7152 * to_light(c.g) + 0.0722 * to_light(c.b);
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// From here on light letters of a slide's size are easy to read.
const EASY_TO_READ: f64 = 3.0;

/// The letters for a box of this colour: light ones, as a diagram's are, where they are easy to read,
/// and else dark.
pub(super) fn letters_on(filled: Rgba) -> Rgba {
    if contrast(Rgba::WHITE, filled) >= EASY_TO_READ { Rgba::WHITE } else { Rgba::BLACK }
}
