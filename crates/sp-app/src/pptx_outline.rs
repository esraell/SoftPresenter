//! The outlines of a `.pptx`'s shapes, as [`Outline`]s: one a shape has of its own (`a:custGeom`,
//! [`custom`]), points worked out by formulas from the shape's size and its adjustments; a
//! connector's ([`connector`]); and how a line is dashed and ended ([`line_look`]). Written from
//! the published format (ECMA-376 part 1, 20.1); no other program's code or table is in it.
//!
//! The file isn't trusted. A formula only reads what was worked out before it, so none can go
//! round; formulas and steps are counted; and a value that is no number (something divided by
//! nothing, the root of less than nothing) is no value: what asks for it has no outline.

use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, TAU};

use roxmltree::Node;
use sp_model::{LineEnd, LineEndForm, LineLook, Outline, OutlinePath, OutlineStep, PathFill, Shape};

/// The most formulas of one shape.
const MOST_FORMULAS: usize = 4096;
/// The longest name, number or formula: real ones are far shorter. One in a layout is read again
/// for each shape that takes it.
const LONGEST: usize = 256;
/// A whole turn: the format counts angles in sixty-thousandths of a degree.
const TURN: f64 = 21_600_000.0;

/// The outline of an `a:custGeom` on a shape of this width and height (in the file's own units,
/// before any group scales it). `None` when it has none that can be drawn.
pub fn custom(geometry: Node, (w, h): (f64, f64)) -> Option<Outline> {
    if !(w.is_finite() && h.is_finite() && w >= 0.0 && h >= 0.0) {
        return None;
    }
    let mut values = Values::new(w, h);
    let formulas =
        ["avLst", "gdLst"].into_iter().flat_map(|list| parts(geometry, list)).filter(|gd| named_element(*gd, "gd"));
    for (n, formula) in formulas.enumerate() {
        if n == MOST_FORMULAS {
            return None;
        }
        let (Some(name), Some(formula)) = (formula.attribute("name"), formula.attribute("fmla")) else { continue };
        if name.len() > LONGEST || formula.len() > LONGEST {
            continue;
        }
        values.set(name, formula);
    }
    let mut steps = 0;
    let mut paths = Vec::new();
    for path in parts(geometry, "pathLst").filter(|path| named_element(*path, "path")) {
        let drawn = path_of(path, &values, (w, h), Outline::MOST_STEPS - steps)?;
        steps += drawn.steps.len();
        paths.push(drawn);
    }
    Outline::new(paths)
}

/// A connector (`a:prstGeom`) on a shape of this width and height: from one corner of its box to the
/// other, by right angles, or in curves round where those would be. Where it turns is the file's to
/// say (`adj1`, a share of the width or height, and so on), else halfway. `None` for other shapes.
pub fn connector(geometry: Node, (w, h): (f64, f64)) -> Option<Outline> {
    if !(w.is_finite() && h.is_finite() && w >= 0.0 && h >= 0.0) {
        return None;
    }
    let name = geometry.attribute("prst")?;
    let (curved, parts_of_it) = match (name.strip_prefix("bentConnector"), name.strip_prefix("curvedConnector")) {
        (Some(parts), _) => (false, parts),
        (_, Some(parts)) => (true, parts),
        _ if name == "straightConnector1" || name == "line" => (false, "1"),
        _ => return None,
    };
    let turn = |name: &str| {
        let set = parts(geometry, "avLst").filter(|gd| named_element(*gd, "gd")).take(16);
        let formula = set.filter(|gd| gd.attribute("name") == Some(name)).find_map(|gd| gd.attribute("fmla"));
        let value = formula.and_then(|formula| formula.trim().strip_prefix("val")?.trim().parse::<f64>().ok());
        value.filter(|value| value.is_finite()).map_or(0.5, |value| value / 100_000.0)
    };
    let (across, down) = (|name| turn(name) * w, |name| turn(name) * h);
    let corners = match parts_of_it {
        "1" => vec![],
        "2" => vec![(w, 0.0)],
        "3" => vec![(across("adj1"), 0.0), (across("adj1"), h)],
        "4" => {
            let (x, y) = (across("adj1"), down("adj2"));
            vec![(x, 0.0), (x, y), (w, y)]
        }
        "5" => {
            let (x, y, on) = (across("adj1"), down("adj2"), across("adj3"));
            vec![(x, 0.0), (x, y), (on, y), (on, h)]
        }
        _ => return None,
    };
    let mut pen = Pen::new((w, h));
    pen.go((0.0, 0.0));
    for (n, corner) in corners.iter().enumerate() {
        if curved {
            // From halfway along one part to halfway along the next.
            let to = corners.get(n + 1).map_or((w, h), |next| ((corner.0 + next.0) / 2.0, (corner.1 + next.1) / 2.0));
            pen.bend(*corner, to);
        } else {
            pen.line(*corner);
        }
    }
    if !curved {
        pen.line((w, h));
    }
    Outline::new(vec![OutlinePath { steps: pen.steps, fill: PathFill::None, line: true }])
}

/// One of the editor's own shapes as an outline, for a picture to be cut to. `None` for a rectangle,
/// round or not.
pub fn of_shape(shape: Shape) -> Option<Outline> {
    let mut pen = Pen::new((1.0, 1.0));
    match shape {
        Shape::Rectangle | Shape::RoundedRect => return None,
        Shape::Ellipse => {
            // As near a circle as four curves come.
            const HOLD: f64 = 0.276_142_4;
            let (near, far) = (0.5 - HOLD, 0.5 + HOLD);
            pen.go((0.5, 0.0));
            for [a, b, to] in [
                [(far, 0.0), (1.0, near), (1.0, 0.5)],
                [(1.0, far), (far, 1.0), (0.5, 1.0)],
                [(near, 1.0), (0.0, far), (0.0, 0.5)],
                [(0.0, near), (near, 0.0), (0.5, 0.0)],
            ] {
                pen.curve(a, b, to);
            }
        }
        _ => {
            for (at, corner) in shape.corners()?.into_iter().enumerate() {
                if at == 0 { pen.go(corner) } else { pen.line(corner) }
            }
        }
    }
    pen.close();
    Outline::new(vec![OutlinePath { steps: pen.steps, fill: PathFill::Own, line: true }])
}

/// The named shapes (`a:prstGeom`) [`named`] can draw.
pub const NAMED: [&str; 10] = [
    "hexagon",
    "octagon",
    "rightArrow",
    "pentagon",
    "star5",
    "downArrow",
    "donut",
    "pie",
    "round2SameRect",
    "circularArrow",
];

/// The outline of one of [`NAMED`] on a shape of this width and height. What each adjustment means,
/// and what it is where the file doesn't say, was measured on the pictures of their first slide that
/// public test decks hold, made by the program that made the deck; which deck, and what was
/// measured, stands at each. `None` for what those don't show.
pub fn named(geometry: Node, (w, h): (f64, f64)) -> Option<Outline> {
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return None;
    }
    let short = w.min(h);
    let given = |name, usual| given(geometry, name, usual);
    let share = |name, usual| given(name, usual).map(|value| value / 100_000.0);
    let mut pen = Pen::new((w, h));
    match geometry.attribute("prst")? {
        // How far its upper and lower sides are cut at each end, of the shorter side. tdf149697 (2110154
        // by 1955409, none given): 0.25; tdf131553 (3086352 by 2657856, 25000): 0.24. `vf` is how high
        // it is: with the usual 115470 it fills its box, others were not seen. One higher than wide
        // was not seen either: that it is the shorter side there too is taken from the other shapes.
        "hexagon" => {
            if given("vf", Some(115_470.0))? != 115_470.0 {
                return None;
            }
            let cut = share("adj", Some(25_000.0))?.max(0.0) * short;
            let cut = cut.min(w / 2.0);
            pen.go((0.0, h / 2.0));
            for to in [(cut, 0.0), (w - cut, 0.0), (w, h / 2.0), (w - cut, h), (cut, h)] {
                pen.line(to);
            }
        }
        // How far each corner is cut, both ways, of the shorter side. PPTWithAttachments (4321175 by
        // 433388, 29287): 0.29 of its height both ways. Where the file gives none it is that number:
        // the one that makes a regular one.
        "octagon" => {
            let cut = share("adj", Some(29_287.0))?.clamp(0.0, 0.5) * short;
            pen.go((0.0, cut));
            let below = [(w, h - cut), (w - cut, h), (cut, h), (0.0, h - cut)];
            for to in [(cut, 0.0), (w - cut, 0.0), (w, cut)].into_iter().chain(below) {
                pen.line(to);
            }
        }
        // How wide its shaft is, of the height, and how long its head, of the shorter side. tdf144616
        // (1139483 by 886265, none given): 0.50 and 0.50; cool15967 (469248 by 548932) and cool16121,
        // both 60000 and 50000: 0.58 and 0.50.
        "rightArrow" => {
            let shaft = share("adj1", Some(50_000.0))?.clamp(0.0, 1.0) * h;
            let neck = w - (share("adj2", Some(50_000.0))?.max(0.0) * short).min(w);
            let (above, below) = ((h - shaft) / 2.0, (h + shaft) / 2.0);
            pen.go((0.0, above));
            for to in [(neck, above), (neck, 0.0), (w, h / 2.0), (neck, h), (neck, below), (0.0, below)] {
                pen.line(to);
            }
        }
        // A regular one, drawn out until it fills its box, which `hf` and `vf` say with their usual
        // values (others were not seen). shape-text-rotate (1417740 by 1317072): 0.04 beside the
        // picture, and 0.28 where it doesn't fill it; tdf84205, a star (2233748 by 1763486), the same.
        // The star's inner points: 11728 is 0.12 of the side, the outer ones being at a half. How far
        // in they are without a number was not seen.
        "pentagon" | "star5" => {
            if given("hf", Some(105_146.0))? != 105_146.0 || given("vf", Some(110_557.0))? != 110_557.0 {
                return None;
            }
            let star = geometry.attribute("prst") == Some("star5");
            let inner = if star { share("adj", None)?.clamp(0.0, 0.5) } else { 0.5 };
            let point = |n: usize| {
                let (sin, cos) = (TAU * n as f64 / 10.0).sin_cos();
                let radius = if star && n % 2 == 1 { inner } else { 0.5 };
                (w * (0.5 + radius * sin * 1.05146), h * (0.552_785 - radius * cos * 1.10557))
            };
            pen.go(point(0));
            for n in (1..10).filter(|n| star || n % 2 == 0) {
                pen.line(point(n));
            }
        }
        // How wide its shaft is, of the width, and how long its head, of the shorter side.
        // tdf128206 (2916621 by 3594538): 0.52 of the width and 0.50 of it; tdf125551 (448902 by
        // 287297): a head of half the height, so the shorter side it is. That the first is the
        // shaft: a right arrow's of 70000 in tdf132302 is 0.70 of its height.
        "downArrow" => {
            let shaft = share("adj1", Some(50_000.0))?.clamp(0.0, 1.0) * w;
            let neck = h - (share("adj2", Some(50_000.0))?.max(0.0) * short).min(h);
            let (left, right) = ((w - shaft) / 2.0, (w + shaft) / 2.0);
            pen.go((left, 0.0));
            for to in [(right, 0.0), (right, neck), (w, neck), (w / 2.0, h), (0.0, neck), (left, neck)] {
                pen.line(to);
            }
        }
        // How thick its ring is, of the shorter side, the same all round.
        // Scene3d_material_highlight (1440000 by 2160000, seen aslant): 0.26, at its sides as above.
        "donut" => {
            let ring = share("adj", Some(25_000.0))?.clamp(0.0, 0.5) * short;
            for inside in [0.0, ring] {
                let radii = (w / 2.0 - inside, h / 2.0 - inside);
                pen.go((w - inside, h / 2.0));
                pen.arc(radii, 0.0, TURN);
                pen.close();
            }
            return Outline::new(vec![OutlinePath { steps: pen.steps, fill: PathFill::Own, line: true }]);
        }
        // From one angle clockwise to the other, as they are seen, also in a box that isn't square:
        // tdf149918 (4320000 by 2880000, from 339 to 90 degrees), and the four of
        // tdf149551_SmartArt_Pie and bnc862510_5. None shows one whose angles the file leaves out.
        "pie" => {
            let (from, to) = (given("adj1", None)? % TURN, given("adj2", None)? % TURN);
            let sweep = (to - from).rem_euclid(TURN);
            if sweep == 0.0 {
                return None;
            }
            let begin = on_circle(from, (w / 2.0, h / 2.0));
            pen.go((w / 2.0, h / 2.0));
            pen.line((w / 2.0 * (1.0 + begin.cos()), h / 2.0 * (1.0 + begin.sin())));
            pen.arc((w / 2.0, h / 2.0), from, sweep);
        }
        // The radius of its two upper corners, and of the lower two, of the shorter side.
        // n862510_2 (3779520 by 5225490, none given): 0.167 above and square below;
        // smartart-rotation2 (2387600 by 2980266, 10500 and 0): 0.102, square below.
        "round2SameRect" => {
            let radius = |name, usual| Some(share(name, Some(usual))?.clamp(0.0, 0.5) * short);
            let (above, below) = (radius("adj1", 16_667.0)?, radius("adj2", 0.0)?);
            let quarter = TURN / 4.0;
            pen.go((0.0, above));
            pen.arc((above, above), 2.0 * quarter, quarter);
            pen.line((w - above, 0.0));
            pen.arc((above, above), 3.0 * quarter, quarter);
            pen.line((w, h - below));
            pen.arc((below, below), 0.0, quarter);
            pen.line((below, h));
            pen.arc((below, below), quarter, quarter);
        }
        // In shares of the side of its box: how thick it is (adj1) and half how wide its head is
        // (adj5), which touches the box; and the angles where it starts (adj4), where its head begins
        // (adj3), and how much further its tip is (adj2). The two of tdf149551_SmartArt_Gear, with
        // all six measures left free, come within 0.004 of the side and, but for the head of one,
        // half a degree. Those are square and give all five. One up to a tenth off square is drawn
        // stretched to its box: if the real one stays round, that is a twentieth off at the edge.
        "circularArrow" if (w - h).abs() <= short / 10.0 => {
            pen = Pen::new((short, short));
            let (thick, half) = (share("adj1", None)? * short, share("adj5", None)? * short);
            let (start, neck, tip) = (given("adj4", None)? % TURN, given("adj3", None)? % TURN, given("adj2", None)?);
            let (middle, sweep) = (short / 2.0 - half, (neck - start).rem_euclid(TURN));
            if !(thick > 0.0 && thick / 2.0 <= half && half < middle && tip > 0.0 && tip < TURN / 4.0 && sweep > 0.0) {
                return None;
            }
            let on = |radius: f64, angle: f64| {
                let (sin, cos) = (angle / TURN * TAU).sin_cos();
                (short / 2.0 + radius * cos, short / 2.0 + radius * sin)
            };
            let (outer, inner) = (middle + thick / 2.0, middle - thick / 2.0);
            pen.go(on(outer, start));
            pen.arc((outer, outer), start, sweep);
            for to in [on(middle + half, neck), on(middle, neck + tip), on(middle - half, neck), on(inner, neck)] {
                pen.line(to);
            }
            pen.arc((inner, inner), neck, -sweep);
        }
        _ => return None,
    }
    pen.close();
    Outline::new(vec![OutlinePath { steps: pen.steps, fill: PathFill::Own, line: true }])
}

/// An adjustment of a named shape, or `usual` where the file gives none. One that can't be read has
/// no value.
fn given(geometry: Node, name: &str, usual: Option<f64>) -> Option<f64> {
    let set = parts(geometry, "avLst").filter(|gd| named_element(*gd, "gd")).take(16);
    match set.into_iter().find(|gd| gd.attribute("name") == Some(name)) {
        None => usual,
        Some(gd) => {
            let value = gd.attribute("fmla")?.trim().strip_prefix("val")?.trim().parse::<f64>().ok();
            value.filter(|value| value.is_finite())
        }
    }
}

/// Whether the file gives a named shape a number other than `usual`.
pub fn is_adjusted(geometry: Node, name: &str, usual: f64) -> bool {
    given(geometry, name, Some(usual)) != Some(usual)
}

/// How a line (`a:ln`) is dashed, and what it begins and ends with. `thin`: how many times its width
/// goes into 2 points, at least 1. The ends of a thinner line are as large as those of a line that wide.
pub fn line_look(line: Node, thin: f32) -> LineLook {
    let child = |name: &str| line.children().find(|child| named_element(*child, name));
    // Lengths drawn and left out, in widths of the line: as the standard's text describes each kind
    // (20.1.10, written from memory of it).
    let known: &[f32] = match child("prstDash").and_then(|dash| dash.attribute("val")) {
        Some("dot") => &[1.0, 3.0],
        Some("dash") => &[4.0, 3.0],
        Some("lgDash") => &[8.0, 3.0],
        Some("dashDot") => &[4.0, 3.0, 1.0, 3.0],
        Some("lgDashDot") => &[8.0, 3.0, 1.0, 3.0],
        Some("lgDashDotDot") => &[8.0, 3.0, 1.0, 3.0, 1.0, 3.0],
        Some("sysDot") => &[1.0, 1.0],
        Some("sysDash") => &[3.0, 1.0],
        Some("sysDashDot") => &[3.0, 1.0, 1.0, 1.0],
        Some("sysDashDotDot") => &[3.0, 1.0, 1.0, 1.0, 1.0, 1.0],
        _ => &[],
    };
    let mut dashes = known.to_vec();
    if dashes.is_empty() {
        // A pattern of its own: each stop a length drawn and one left out, in thousandths of a
        // hundredth.
        let stops = parts(line, "custDash").filter(|stop| named_element(*stop, "ds")).take(LineLook::MOST_DASHES / 2);
        let length = |stop: Node, name: &str| stop.attribute(name).and_then(share_of).unwrap_or(0.0) as f32;
        dashes = stops.flat_map(|stop| [length(stop, "d"), length(stop, "sp")]).collect();
    }
    let end = |name: &str| {
        let end = child(name)?;
        let form = match end.attribute("type")? {
            "triangle" => LineEndForm::Triangle,
            "stealth" => LineEndForm::Barbed,
            "arrow" => LineEndForm::Open,
            "diamond" => LineEndForm::Diamond,
            "oval" => LineEndForm::Round,
            _ => return None,
        };
        // In widths of the line. The standard only says small, medium and large: how large those are,
        // and the 2 points, is what LibreOffice found (oox/source/drawingml/lineproperties.cxx).
        let more = if form == LineEndForm::Open { 0.5 } else { 0.0 };
        let size = |name: &str| {
            let widths = match end.attribute(name) {
                Some("sm") => 2.0,
                Some("lg") => 5.0,
                _ => 3.0,
            };
            ((widths + more) * thin.max(1.0)).min(LineEnd::MOST)
        };
        Some(LineEnd { form, width: size("w"), length: size("len") })
    };
    LineLook { dashes, start: end("headEnd"), end: end("tailEnd") }
}

/// A share as the format writes one: `50%`, or in thousandths of a hundredth.
fn share_of(text: &str) -> Option<f64> {
    let share = match text.strip_suffix('%') {
        Some(percent) => percent.parse::<f64>().ok()? / 100.0,
        None => text.parse::<f64>().ok()? / 100_000.0,
    };
    share.is_finite().then_some(share)
}

fn named_element(node: Node, name: &str) -> bool {
    node.is_element() && node.tag_name().name() == name
}

/// The elements in the first `list` of a node.
fn parts<'a, 'i>(node: Node<'a, 'i>, list: &'a str) -> impl Iterator<Item = Node<'a, 'i>> {
    let list = node.children().find(|child| named_element(*child, list));
    list.into_iter().flat_map(|list| list.children()).filter(Node::is_element)
}

/// What the formulas can name: the shape's measures, and the formulas before them.
struct Values<'a>(HashMap<&'a str, Option<f64>>);

impl<'a> Values<'a> {
    fn new(w: f64, h: f64) -> Values<'a> {
        let (short, long) = (w.min(h), w.max(h));
        let known = [
            ("l", 0.0),
            ("t", 0.0),
            ("r", w),
            ("b", h),
            ("w", w),
            ("h", h),
            ("hc", w / 2.0),
            ("vc", h / 2.0),
            ("ss", short),
            ("ls", long),
            ("wd2", w / 2.0),
            ("wd3", w / 3.0),
            ("wd4", w / 4.0),
            ("wd5", w / 5.0),
            ("wd6", w / 6.0),
            ("wd8", w / 8.0),
            ("wd10", w / 10.0),
            ("wd12", w / 12.0),
            ("wd32", w / 32.0),
            ("hd2", h / 2.0),
            ("hd3", h / 3.0),
            ("hd4", h / 4.0),
            ("hd5", h / 5.0),
            ("hd6", h / 6.0),
            ("hd8", h / 8.0),
            ("hd10", h / 10.0),
            ("hd12", h / 12.0),
            ("hd32", h / 32.0),
            ("ssd2", short / 2.0),
            ("ssd4", short / 4.0),
            ("ssd6", short / 6.0),
            ("ssd8", short / 8.0),
            ("ssd16", short / 16.0),
            ("ssd32", short / 32.0),
            ("cd2", TURN / 2.0),
            ("cd4", TURN / 4.0),
            ("cd8", TURN / 8.0),
            ("3cd4", TURN * 3.0 / 4.0),
            ("3cd8", TURN * 3.0 / 8.0),
            ("5cd8", TURN * 5.0 / 8.0),
            ("7cd8", TURN * 7.0 / 8.0),
        ];
        Values(known.into_iter().map(|(name, value)| (name, Some(value))).collect())
    }

    fn set(&mut self, name: &'a str, formula: &str) {
        let value = self.work_out(formula);
        self.0.insert(name, value);
    }

    /// A number as it is written, or what a name stands for.
    fn of(&self, word: &str) -> Option<f64> {
        match self.0.get(word) {
            Some(value) => *value,
            None => word.parse().ok().filter(|value: &f64| value.is_finite()),
        }
    }

    fn work_out(&self, formula: &str) -> Option<f64> {
        let mut words = formula.split_ascii_whitespace();
        let what = words.next()?;
        let mut next = || words.next().and_then(|word| self.of(word));
        let radians = |angle: f64| angle / TURN * TAU;
        let value = match what {
            "val" => next()?,
            "abs" => next()?.abs(),
            "sqrt" => next()?.sqrt(),
            "max" => next()?.max(next()?),
            "min" => next()?.min(next()?),
            "sin" => next()? * radians(next()?).sin(),
            "cos" => next()? * radians(next()?).cos(),
            "tan" => next()? * radians(next()?).tan(),
            // The angle of the point (x, y).
            "at2" => {
                let (x, y) = (next()?, next()?);
                y.atan2(x) / TAU * TURN
            }
            "*/" | "+-" | "+/" | "?:" | "mod" | "pin" | "cat2" | "sat2" => {
                let (x, y, z) = (next()?, next()?, next()?);
                match what {
                    "*/" => x * y / z,
                    "+-" => x + y - z,
                    "+/" => (x + y) / z,
                    "?:" => {
                        if x > 0.0 {
                            y
                        } else {
                            z
                        }
                    }
                    "mod" => x.hypot(y).hypot(z),
                    // y, held between x and z.
                    "pin" => {
                        if y < x {
                            x
                        } else if y > z {
                            z
                        } else {
                            y
                        }
                    }
                    "cat2" => x * z.atan2(y).cos(),
                    _ => x * z.atan2(y).sin(),
                }
            }
            _ => return None,
        };
        value.is_finite().then_some(value)
    }

    fn attribute(&self, node: Node, name: &str) -> Option<f64> {
        self.of(node.attribute(name).filter(|word| word.len() <= LONGEST)?.trim())
    }
}

/// One `a:path`, of at most `room` steps. Its points are counted in its own width and height when
/// it gives them, else in the shape's.
fn path_of(path: Node, values: &Values, (w, h): (f64, f64), room: usize) -> Option<OutlinePath> {
    let own = |name| values.attribute(path, name).filter(|side| *side > 0.0);
    let (w, h) = (own("w").unwrap_or(w), own("h").unwrap_or(h));
    let mut pen = Pen::new((w, h));
    for step in path.children().filter(Node::is_element) {
        let mut points = step
            .children()
            .filter(|child| named_element(*child, "pt"))
            .map(|point| Some((values.attribute(point, "x")?, values.attribute(point, "y")?)));
        let mut point = || points.next().flatten();
        match step.tag_name().name() {
            "moveTo" => pen.go(point()?),
            "lnTo" => pen.line(point()?),
            "cubicBezTo" => pen.curve(point()?, point()?, point()?),
            "quadBezTo" => {
                let (by, to) = (point()?, point()?);
                pen.bend(by, to);
            }
            "arcTo" => {
                let of = |name| values.attribute(step, name);
                pen.arc((of("wR")?.abs(), of("hR")?.abs()), of("stAng")?, of("swAng")?);
            }
            "close" => pen.close(),
            _ => return None,
        }
        if pen.steps.len() > room {
            return None;
        }
    }
    let fill = match path.attribute("fill") {
        Some("none") => PathFill::None,
        Some("lighten") => PathFill::Lighter,
        Some("lightenLess") => PathFill::SlightlyLighter,
        Some("darken") => PathFill::Darker,
        Some("darkenLess") => PathFill::SlightlyDarker,
        _ => PathFill::Own,
    };
    let line = !matches!(path.attribute("stroke"), Some("0" | "false"));
    Some(OutlinePath { steps: pen.steps, fill, line })
}

/// The angle on the circle an ellipse is squeezed from, in radians, of the point seen at `angle`
/// from the ellipse's middle: that is how the format counts. Both lie in the same quarter, so the
/// one is the other and less than a quarter turn.
fn on_circle(angle: f64, (rx, ry): (f64, f64)) -> f64 {
    let seen = angle / TURN * TAU;
    let (sin, cos) = seen.sin_cos();
    if rx > 0.0 && ry > 0.0 { seen + (rx * sin).atan2(ry * cos) - sin.atan2(cos) } else { seen }
}

/// Draws a path in its own units, and keeps it as shares of its size.
struct Pen {
    size: (f64, f64),
    at: (f64, f64),
    start: (f64, f64),
    steps: Vec<OutlineStep>,
}

impl Pen {
    fn new(size: (f64, f64)) -> Pen {
        Pen { size, at: (0.0, 0.0), start: (0.0, 0.0), steps: Vec::new() }
    }

    /// A point as a share of the size. A shape with no width has all its points at its left.
    fn share(&self, (x, y): (f64, f64)) -> [f32; 2] {
        let of = |v: f64, side: f64| if side > 0.0 { (v / side) as f32 } else { 0.0 };
        [of(x, self.size.0), of(y, self.size.1)]
    }

    fn go(&mut self, to: (f64, f64)) {
        (self.at, self.start) = (to, to);
        self.steps.push(OutlineStep::Move(self.share(to)));
    }

    fn line(&mut self, to: (f64, f64)) {
        self.at = to;
        self.steps.push(OutlineStep::Line(self.share(to)));
    }

    fn curve(&mut self, a: (f64, f64), b: (f64, f64), to: (f64, f64)) {
        self.at = to;
        self.steps.push(OutlineStep::Curve(self.share(a), self.share(b), self.share(to)));
    }

    /// A curve of one control point (a quadratic Bézier).
    fn bend(&mut self, by: (f64, f64), to: (f64, f64)) {
        let toward = |end: (f64, f64)| (end.0 + (by.0 - end.0) * 2.0 / 3.0, end.1 + (by.1 - end.1) * 2.0 / 3.0);
        self.curve(toward(self.at), toward(to), to);
    }

    fn close(&mut self) {
        self.at = self.start;
        self.steps.push(OutlineStep::Close);
    }

    /// Part of an ellipse of these radii from where the pen is, which is at the angle `from` on it,
    /// on through `sweep` (clockwise when more than 0), at most once round.
    fn arc(&mut self, (rx, ry): (f64, f64), from: f64, sweep: f64) {
        let (from, sweep) = (from % TURN, sweep.clamp(-TURN, TURN));
        let begin = on_circle(from, (rx, ry));
        self.turn((rx, ry), begin, on_circle(from + sweep, (rx, ry)) - begin);
    }

    /// The same by angles on the circle the ellipse is squeezed from, in radians.
    fn turn(&mut self, (rx, ry): (f64, f64), begin: f64, turn: f64) {
        let middle = (self.at.0 - rx * begin.cos(), self.at.1 - ry * begin.sin());
        let pieces = ((turn.abs() / FRAC_PI_2 - 1e-6).ceil()).clamp(0.0, 4.0) as usize;
        let each = turn / pieces.max(1) as f64;
        // How far a curve's control points lie along its ends' directions, to follow a circle.
        let reach = 4.0 / 3.0 * (each / 4.0).tan();
        for piece in 0..pieces {
            let (a, b) = (begin + each * piece as f64, begin + each * (piece + 1) as f64);
            let on = |angle: f64, along: f64| {
                let (sin, cos) = angle.sin_cos();
                (middle.0 + rx * (cos - along * sin), middle.1 + ry * (sin + along * cos))
            };
            self.curve(on(a, reach), on(b, -reach), on(b, 0.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use OutlineStep::{Close, Curve, Line, Move};

    fn read(inside: &str, size: (f64, f64)) -> Option<Outline> {
        let text = format!(r#"<a:custGeom xmlns:a="urn:a">{inside}</a:custGeom>"#);
        let document = roxmltree::Document::parse(&text).unwrap();
        custom(document.root_element(), size)
    }

    /// A shape 200 by 100 with one path of these steps.
    fn steps(path: &str) -> Option<Vec<OutlineStep>> {
        let read = read(&format!("<a:pathLst><a:path>{path}</a:path></a:pathLst>"), (200.0, 100.0))?;
        Some(read.paths()[0].steps.clone())
    }

    /// A formula's value on a shape 200 by 100, whose adjustment `adj` is 50000.
    fn worth(formula: &str) -> Option<f64> {
        let mut values = Values::new(200.0, 100.0);
        values.set("adj", "val 50000");
        values.work_out(formula)
    }

    /// A named shape's points where its steps end, with these adjustments.
    fn named_ends(name: &str, set: &[(&str, f64)], size: (f64, f64)) -> Option<Vec<[f32; 2]>> {
        let set: String = set.iter().map(|(n, v)| format!(r#"<a:gd name="{n}" fmla="val {v}"/>"#)).collect();
        let text = format!(r#"<a:prstGeom xmlns:a="urn:a" prst="{name}"><a:avLst>{set}</a:avLst></a:prstGeom>"#);
        let read = named(roxmltree::Document::parse(&text).unwrap().root_element(), size)?;
        let [path] = read.paths() else { panic!("one path") };
        assert!(path.line && path.fill == PathFill::Own);
        let end = |step: &OutlineStep| match *step {
            Move(to) | Line(to) | Curve(_, _, to) => Some(to),
            Close => None,
        };
        Some(path.steps.iter().filter_map(end).collect())
    }

    fn about(found: &[[f32; 2]], expected: &[[f32; 2]]) {
        let near = |(a, b): (&[f32; 2], &[f32; 2])| (a[0] - b[0]).abs() < 2e-3 && (a[1] - b[1]).abs() < 2e-3;
        assert!(found.len() == expected.len() && found.iter().zip(expected).all(near), "{found:?}, not {expected:?}");
    }

    /// In a box of 200 by 100, whose shorter side is 100.
    #[test]
    fn named_shapes_as_they_usually_are_and_adjusted() {
        let wide = (200.0, 100.0);
        let six = |cut: f32| [[0.0, 0.5], [cut, 0.0], [1.0 - cut, 0.0], [1.0, 0.5], [1.0 - cut, 1.0], [cut, 1.0]];
        about(&named_ends("hexagon", &[], wide).unwrap(), &six(0.125));
        about(&named_ends("hexagon", &[("adj", 40_000.0), ("vf", 115_470.0)], wide).unwrap(), &six(0.2));
        assert_eq!(named_ends("hexagon", &[("vf", 100_000.0)], wide), None, "none like it was seen");
        let eight = |x: f32, y: f32| {
            let above = [[0.0, y], [x, 0.0], [1.0 - x, 0.0], [1.0, y]];
            [above, [[1.0, 1.0 - y], [1.0 - x, 1.0], [x, 1.0], [0.0, 1.0 - y]]].concat()
        };
        about(&named_ends("octagon", &[], wide).unwrap(), &eight(0.146_4, 0.292_9));
        about(&named_ends("octagon", &[("adj", 50_000.0)], wide).unwrap(), &eight(0.25, 0.5));
        let right = |above: f32, neck: f32| {
            let below = 1.0 - above;
            [[0.0, above], [neck, above], [neck, 0.0], [1.0, 0.5], [neck, 1.0], [neck, below], [0.0, below]]
        };
        about(&named_ends("rightArrow", &[], wide).unwrap(), &right(0.25, 0.75));
        about(&named_ends("rightArrow", &[("adj1", 60_000.0), ("adj2", 20_000.0)], wide).unwrap(), &right(0.2, 0.9));

        // It reaches all four sides, as a star does.
        let five = [[0.5, 0.0], [1.0, 0.382], [0.809, 1.0], [0.191, 1.0], [0.0, 0.382]];
        about(&named_ends("pentagon", &[], wide).unwrap(), &five);
        let star = named_ends("star5", &[("adj", 11_728.0)], wide).unwrap();
        about(&star.iter().copied().step_by(2).collect::<Vec<_>>(), &five);
        about(&star[5..6], &[[0.5, 0.682_4]]);
        assert_eq!(named_ends("star5", &[], wide), None, "nothing shows how far in its points usually are");
        assert_eq!(named_ends("pentagon", &[("hf", 90_000.0)], wide), None);
        let arrow = |left: f32, neck: f32| {
            let right = 1.0 - left;
            [[left, 0.0], [right, 0.0], [right, neck], [1.0, neck], [0.5, 1.0], [0.0, neck], [left, neck]]
        };
        about(&named_ends("downArrow", &[], wide).unwrap(), &arrow(0.25, 0.5));
        about(&named_ends("downArrow", &[("adj1", 60_000.0), ("adj2", 20_000.0)], wide).unwrap(), &arrow(0.2, 0.8));

        let ring = |x: f32, y: f32| {
            let round = |x: f32, y: f32| [[1.0 - x, 0.5], [0.5, 1.0 - y], [x, 0.5], [0.5, y], [1.0 - x, 0.5]];
            [round(0.0, 0.0), round(x, y)].concat()
        };
        about(&named_ends("donut", &[], wide).unwrap(), &ring(0.125, 0.25));
        about(&named_ends("donut", &[("adj", 1853.0)], wide).unwrap(), &ring(0.009_265, 0.018_53));

        let rounded = |(ax, ay): (f32, f32), (bx, by): (f32, f32)| {
            let above = [[0.0, ay], [ax, 0.0], [1.0 - ax, 0.0], [1.0, ay]];
            [above, [[1.0, 1.0 - by], [1.0 - bx, 1.0], [bx, 1.0], [0.0, 1.0 - by]]].concat()
        };
        about(&named_ends("round2SameRect", &[], wide).unwrap(), &rounded((0.083_33, 0.166_67), (0.0, 0.0)));
        let both = [("adj1", 50_000.0), ("adj2", 10_000.0)];
        about(&named_ends("round2SameRect", &both, wide).unwrap(), &rounded((0.25, 0.5), (0.05, 0.1)));

        // A quarter below, and one from 45 degrees as it is seen, which isn't halfway along the arc.
        let quarter = [("adj1", 0.0), ("adj2", 5_400_000.0)];
        about(&named_ends("pie", &quarter, wide).unwrap(), &[[0.5, 0.5], [1.0, 0.5], [0.5, 1.0]]);
        let part = [("adj1", 2_700_000.0), ("adj2", 5_400_000.0)];
        about(&named_ends("pie", &part, wide).unwrap(), &[[0.5, 0.5], [0.723_6, 0.947_2], [0.5, 1.0]]);
        assert_eq!(named_ends("pie", &[], wide), None, "nothing shows what its angles usually are");

        let all =
            [("adj1", 4687.0), ("adj2", 299_029.0), ("adj3", 2_500_236.0), ("adj4", 15_896_029.0), ("adj5", 5469.0)];
        let square = (100.0, 100.0);
        let round = named_ends("circularArrow", &all, square).unwrap();
        about(&round[..1], &[[0.458_6, 0.033_1]]);
        // Its head: out to half the side, the tip, and in.
        let at = round.iter().position(|to| (to[0] - 0.873_5).abs() < 2e-3).unwrap();
        about(&round[at..at + 3], &[[0.873_5, 0.832_4], [0.805_7, 0.823_8], [0.791_8, 0.759_7]]);
        let mut wider = all;
        wider[4].1 = 10_000.0;
        let wider = named_ends("circularArrow", &wider, square).unwrap();
        about(&wider[at..=at], &[[0.873_5, 0.832_4]]);
        about(&wider[at + 2..at + 3], &[[0.724_1, 0.699_5]]);
        about(&named_ends("circularArrow", &all, (109.0, 100.0)).unwrap(), &round);
        assert_eq!(named_ends("circularArrow", &all, wide), None, "only square ones were seen");
        assert_eq!(named_ends("circularArrow", &all[..4], square), None);
        assert_eq!(named_ends("snip2DiagRect", &[], wide), None);
    }

    /// Whatever numbers a file gives, a named shape is an outline or none.
    #[test]
    fn named_shapes_take_any_numbers() {
        let numbers = [-1e300, -5e9, -1.0, 0.0, 1.0, 50_000.0, 21_600_000.0, 1e9, 1e300];
        for name in NAMED {
            for size in [(0.0, 5.0), (5.0, 0.0), (1e-300, 1.0), (1.0, 1e300), (1e12, 1e12), (f64::NAN, 1.0)] {
                for a in numbers {
                    for b in numbers {
                        let set = [("adj", a), ("adj1", a), ("adj2", b), ("adj3", b), ("adj4", a), ("adj5", b)];
                        let ends = named_ends(name, &set, size).unwrap_or_default();
                        assert!(
                            ends.iter().flatten().all(|v| v.is_finite() && v.abs() < 100.0),
                            "{name} {size:?} {set:?}"
                        );
                    }
                }
            }
        }
    }

    const TRIANGLE: &str = r#"<a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="r" y="vc"/></a:lnTo>
        <a:lnTo><a:pt x="0" y="b"/></a:lnTo><a:close/>"#;

    #[test]
    fn a_shapes_points_are_worked_out_from_its_size_and_adjustments() {
        let point = r#"<a:avLst><a:gd name="adj" fmla="val 25000"/></a:avLst>
            <a:gdLst><a:gd name="in" fmla="*/ w adj 100000"/><a:gd name="x" fmla="+- r 0 in"/></a:gdLst>
            <a:pathLst><a:path><a:moveTo><a:pt x="l" y="t"/></a:moveTo><a:lnTo><a:pt x="x" y="vc"/></a:lnTo></a:path></a:pathLst>"#;
        let read = read(point, (200.0, 100.0)).unwrap();
        assert_eq!(read.paths()[0].steps, [Move([0.0, 0.0]), Line([0.75, 0.5])]);
        assert_eq!(steps(TRIANGLE).unwrap(), [Move([0.0, 0.0]), Line([1.0, 0.5]), Line([0.0, 1.0]), Close]);
    }

    #[test]
    fn each_kind_of_formula() {
        for (formula, value) in [
            ("val 7", 7.0),
            ("*/ w adj 100000", 100.0),
            ("+- w h 50", 250.0),
            ("+/ w h 3", 100.0),
            ("?: 1 2 3", 2.0),
            ("?: 0 2 3", 3.0),
            ("abs -4", 4.0),
            ("sqrt 81", 9.0),
            ("max w h", 200.0),
            ("min w h", 100.0),
            ("mod 2 3 6", 7.0),
            ("pin 0 adj 100", 100.0),
            ("pin 0 -5 100", 0.0),
            ("pin 0 5 100", 5.0),
            ("sin 10 cd4", 10.0),
            ("cos 10 cd2", -10.0),
            ("tan 10 cd8", 10.0),
            ("at2 1 1", TURN / 8.0),
            ("at2 0 1", TURN / 4.0),
            ("cat2 10 3 4", 6.0),
            ("sat2 10 3 4", 8.0),
        ] {
            let worked_out = worth(formula).unwrap_or(f64::NAN);
            assert!((worked_out - value).abs() < 1e-6, "{formula}: {worked_out}, not {value}");
        }
        for none in [
            "*/ 1 2 0",
            "+/ 1 2 0",
            "*/ 0 0 0",
            "sqrt -1",
            "val",
            "val nan",
            "val inf",
            "+- 1 2",
            "",
            "exec 1",
            "val nobody",
        ] {
            assert_eq!(worth(none), None, "{none:?}");
        }
    }

    #[test]
    fn a_path_has_its_own_measure_fill_and_line() {
        let two = format!(
            r#"<a:pathLst><a:path w="4" h="2" fill="darkenLess" stroke="0"><a:moveTo><a:pt x="1" y="1"/></a:moveTo>
            <a:lnTo><a:pt x="4" y="2"/></a:lnTo></a:path><a:path fill="none">{TRIANGLE}</a:path></a:pathLst>"#
        );
        let read = read(&two, (200.0, 100.0)).unwrap();
        let [shade, edge] = read.paths() else { panic!("two paths") };
        assert_eq!(shade.steps, [Move([0.25, 0.5]), Line([1.0, 1.0])]);
        assert_eq!(
            (shade.fill, shade.line, edge.fill, edge.line),
            (PathFill::SlightlyDarker, false, PathFill::None, true)
        );
    }

    /// Where each step of a path ends, as points on a shape 200 by 100.
    fn ends(path: &str) -> Vec<(f32, f32)> {
        let end = |step: &OutlineStep| match *step {
            Move(to) | Line(to) | Curve(_, _, to) => Some(((to[0] * 200.0).round(), (to[1] * 100.0).round())),
            Close => None,
        };
        steps(path).unwrap().iter().filter_map(end).collect()
    }

    #[test]
    fn an_arc_goes_round_its_ellipse_from_where_the_pen_is() {
        let from = |x: &str, y: &str, arc: &str| {
            ends(&format!(r#"<a:moveTo><a:pt x="{x}" y="{y}"/></a:moveTo><a:arcTo {arc}/>"#))
        };
        // Half round the top, from the left, clockwise.
        let half = from("l", "vc", r#"wR="wd2" hR="hd2" stAng="cd2" swAng="cd2""#);
        assert_eq!(half, [(0.0, 50.0), (100.0, 0.0), (200.0, 50.0)]);
        // The other way round, along the bottom.
        let half = from("l", "vc", r#"wR="wd2" hR="hd2" stAng="cd2" swAng="-10800000""#);
        assert_eq!(half, [(0.0, 50.0), (100.0, 100.0), (200.0, 50.0)]);
        // Once round and no more, however far it is told to go.
        for sweep in ["21600000", "9e99"] {
            let whole = from("l", "vc", &format!(r#"wR="wd2" hR="hd2" stAng="cd2" swAng="{sweep}""#));
            assert_eq!(whole, [(0.0, 50.0), (100.0, 0.0), (200.0, 50.0), (100.0, 100.0), (0.0, 50.0)]);
        }
        // An angle is the one seen from the middle: at an eighth of a turn, x and y are the same
        // distance from it, on a flat ellipse too (100 by 50: 44.7 each way).
        let seen = from("r", "vc", r#"wR="wd2" hR="hd2" stAng="0" swAng="cd8""#);
        assert_eq!(seen, [(200.0, 50.0), (145.0, 95.0)]);
        // Across where the angles start again, and with no radius or no sweep.
        let over = from("hc", "t", r#"wR="wd2" hR="hd2" stAng="3cd4" swAng="cd2""#);
        assert_eq!(over, [(100.0, 0.0), (200.0, 50.0), (100.0, 100.0)]);
        assert!(
            steps(r#"<a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:arcTo wR="5" hR="5" stAng="0" swAng="0"/>"#).is_none()
        );
        assert_eq!(from("l", "t", r#"wR="0" hR="0" stAng="0" swAng="cd2""#).last(), Some(&(0.0, 0.0)));
    }

    #[test]
    fn a_connector_turns_where_the_file_says() {
        let read = |name: &str, set: &str, size| {
            let text = format!(r#"<a:prstGeom xmlns:a="urn:a" prst="{name}"><a:avLst>{set}</a:avLst></a:prstGeom>"#);
            connector(roxmltree::Document::parse(&text).unwrap().root_element(), size)
        };
        let steps = |name: &str, set: &str| read(name, set, (200.0, 100.0)).unwrap().paths()[0].steps.clone();
        let (start, end) = (Move([0.0, 0.0]), Line([1.0, 1.0]));
        assert_eq!(steps("straightConnector1", ""), [start, end]);
        assert_eq!(steps("bentConnector2", ""), [start, Line([1.0, 0.0]), end]);
        assert_eq!(steps("bentConnector3", ""), [start, Line([0.5, 0.0]), Line([0.5, 1.0]), end]);
        // Out past the box and back.
        let past = r#"<a:gd name="adj1" fmla="val 125000"/>"#;
        assert_eq!(steps("bentConnector3", past), [start, Line([1.25, 0.0]), Line([1.25, 1.0]), end]);
        assert_eq!(steps("bentConnector5", "").len(), 6);
        let curved = steps("curvedConnector3", "");
        assert!(matches!(curved[..], [_, Curve(_, _, [0.5, 0.5]), Curve(_, _, [1.0, 1.0])]), "{curved:?}");
        for none in ["homePlate", "bentConnector9", "flowChartConnector", ""] {
            assert_eq!(read(none, "", (200.0, 100.0)), None, "{none:?}");
        }
        let bad = r#"<a:gd name="adj1" fmla="val nan"/>"#;
        assert_eq!(steps("bentConnector3", bad), steps("bentConnector3", ""));
        assert_eq!(read("bentConnector3", r#"<a:gd name="adj1" fmla="val 1e300"/>"#, (200.0, 100.0)), None);
        assert!(read("bentConnector3", "", (200.0, 0.0)).is_some());
    }

    #[test]
    fn a_line_is_dashed_and_ended_as_the_file_says() {
        let look = |inside: &str| {
            let text = format!(r#"<a:ln xmlns:a="urn:a">{inside}</a:ln>"#);
            line_look(roxmltree::Document::parse(&text).unwrap().root_element(), 1.0)
        };
        assert_eq!(look(r#"<a:prstDash val="solid"/><a:headEnd type="none"/><a:tailEnd/>"#), LineLook::default());
        let arrow =
            look(r#"<a:prstDash val="dashDot"/><a:headEnd type="oval" w="sm" len="lg"/><a:tailEnd type="triangle"/>"#);
        assert_eq!(arrow.dashes, [4.0, 3.0, 1.0, 3.0]);
        assert_eq!(arrow.start, Some(LineEnd { form: LineEndForm::Round, width: 2.0, length: 5.0 }));
        assert_eq!(arrow.end, Some(LineEnd { form: LineEndForm::Triangle, width: 3.0, length: 3.0 }));
        // An open one is half a width more, and on a line of half a point each is as on one of two.
        let ends =
            r#"<a:ln xmlns:a="urn:a"><a:headEnd type="arrow" len="sm"/><a:tailEnd type="stealth" w="lg"/></a:ln>"#;
        let ends = roxmltree::Document::parse(ends).unwrap();
        for (thin, times) in [(1.0, 1.0), (4.0, 4.0), (0.25, 1.0), (f32::NAN, 1.0), (1e9, 1e9)] {
            let thin = line_look(ends.root_element(), thin);
            let end = |form, width: f32, length: f32| {
                let most = |widths: f32| (widths * times).min(LineEnd::MOST);
                Some(LineEnd { form, width: most(width), length: most(length) })
            };
            assert_eq!(thin.start, end(LineEndForm::Open, 3.5, 2.5));
            assert_eq!(thin.end, end(LineEndForm::Barbed, 5.0, 3.0));
        }
        let own = look(r#"<a:custDash><a:ds d="300000" sp="100000"/><a:ds d="100%" sp="nan"/></a:custDash>"#);
        assert_eq!(own.dashes, [3.0, 1.0, 1.0, 0.0]);
        assert_eq!(
            look(&format!("<a:custDash>{}</a:custDash>", "<a:ds/>".repeat(99))).dashes.len(),
            LineLook::MOST_DASHES
        );
    }

    #[test]
    fn a_curve_of_one_control_point_is_the_same_curve_with_two() {
        let read = steps(
            r#"<a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:quadBezTo><a:pt x="150" y="0"/><a:pt x="150" y="75"/></a:quadBezTo>"#,
        );
        assert_eq!(read.unwrap(), [Move([0.0, 0.0]), Curve([0.5, 0.0], [0.75, 0.25], [0.75, 0.75])]);
    }

    #[test]
    fn what_cant_be_worked_out_has_no_outline() {
        let to = |x: &str| format!(r#"<a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="{x}" y="1"/></a:lnTo>"#);
        assert!(steps(&to("5")).is_some());
        for bad in ["", "NaN", "inf", "1e400", "1e300", "nobody"] {
            assert_eq!(steps(&to(bad)), None, "{bad:?}");
        }
        for bad in ["<a:lnTo/>", "<a:close/>", "<a:arcTo/>", "<a:spin/>", ""] {
            assert_eq!(steps(bad), None, "{bad:?}");
        }
        assert_eq!(read("", (200.0, 100.0)), None);
        for size in [(f64::NAN, 1.0), (1.0, f64::INFINITY), (-1.0, 1.0)] {
            assert_eq!(read(&format!("<a:pathLst><a:path>{TRIANGLE}</a:path></a:pathLst>"), size), None);
        }
        // A line straight across has no height.
        let flat = read(&format!("<a:pathLst><a:path>{TRIANGLE}</a:path></a:pathLst>"), (200.0, 0.0)).unwrap();
        assert_eq!(flat.paths()[0].steps, [Move([0.0, 0.0]), Line([1.0, 0.0]), Line([0.0, 0.0]), Close]);
        // A formula with no value is only missed by what asks for it; one that names itself or a
        // later one has none.
        let with = |formulas: &str, x: &str| {
            read(
                &format!("<a:gdLst>{formulas}</a:gdLst><a:pathLst><a:path>{}</a:path></a:pathLst>", to(x)),
                (200.0, 100.0),
            )
        };
        let round =
            r#"<a:gd name="a" fmla="+- a 1 0"/><a:gd name="b" fmla="+- c 1 0"/><a:gd name="c" fmla="*/ 1 1 0"/>"#;
        assert!(with(round, "5").is_some());
        for name in ["a", "b", "c"] {
            assert_eq!(with(round, name), None, "{name}");
        }
        let many = |count: usize| r#"<a:gd name="a" fmla="val 1"/>"#.repeat(count);
        assert!(with(&many(MOST_FORMULAS), "a").is_some());
        assert_eq!(with(&many(MOST_FORMULAS + 1), "a"), None);
        assert_eq!(steps(&(to("5") + &r#"<a:lnTo><a:pt x="1" y="1"/></a:lnTo>"#.repeat(Outline::MOST_STEPS))), None);
    }
}
