//! The named forms of a `.pptx` (`a:prstGeom`), as data: `forms.txt` says of each what its numbers
//! usually are, how its points are worked out from them, its paths, and where its words stand. It
//! says at its head where they are from (LibreOffice's table of forms, MPL 2.0) and how each line is
//! written. What it says goes through the same formulas and the same pen as an outline a shape has
//! of its own.

use std::collections::HashMap;
use std::sync::LazyLock;

use roxmltree::Node;
use sp_model::{Outline, OutlinePath, PathFill};

use super::{Pen, Values, given, named_element, parts};

/// One form.
#[derive(Default)]
struct Form {
    /// Its numbers, and what each is where the file gives none (`None`: the file has to).
    numbers: Vec<(&'static str, Option<f64>)>,
    /// Points worked out from them, in this order: a name and its formula.
    points: Vec<(&'static str, &'static str)>,
    paths: Vec<Vec<&'static str>>,
    /// The sides (left, top, right, bottom) of where its words stand.
    words: Option<[&'static str; 4]>,
    /// Its picture was only seen square and with its usual numbers.
    square: bool,
    /// No picture of it was seen.
    unseen: bool,
}

static FORMS: LazyLock<HashMap<&'static str, Form>> = LazyLock::new(|| read(include_str!("forms.txt")));

/// The lines words are bent by (`a:prstTxWarp`), written the same way.
static WARPS: LazyLock<HashMap<&'static str, Form>> = LazyLock::new(|| read(include_str!("warps.txt")));

fn read(table: &'static str) -> HashMap<&'static str, Form> {
    let mut forms: HashMap<&str, Form> = HashMap::new();
    let (mut name, mut in_path) = ("", false);
    for line in table.lines().filter(|line| !line.is_empty() && !line.starts_with('#')) {
        // A line that begins with a space goes on with the path before it.
        let (what, rest) = line.split_once(' ').unwrap_or((line, ""));
        if what == "form" {
            let mut words = rest.split_ascii_whitespace();
            name = words.next().unwrap_or("");
            let mut form = Form::default();
            for word in words {
                match word.split_once('=') {
                    Some((name, usual)) => form.numbers.push((name, usual.parse().ok())),
                    None if word == "unseen" => form.unseen = true,
                    None => form.square |= word == "square",
                }
            }
            forms.insert(name, form);
            continue;
        }
        let Some(form) = forms.get_mut(name) else { continue };
        match what {
            "set" => form.points.extend(rest.split(" ; ").filter_map(|point| point.trim().split_once(' '))),
            "path" => form.paths.push(rest.split_ascii_whitespace().collect()),
            "words" => form.words = rest.split_ascii_whitespace().collect::<Vec<_>>().try_into().ok(),
            "" if in_path => {
                let path = form.paths.last_mut();
                path.into_iter().for_each(|path| path.extend(rest.split_ascii_whitespace()));
            }
            _ => {}
        }
        in_path = matches!(what, "path" | "");
    }
    forms
}

/// Whether we have an outline for a form of this name.
pub fn has(name: &str) -> bool {
    FORMS.get(name).is_some_and(|form| !form.paths.is_empty())
}

/// How many formulas drawing a form takes: they count as work, as those a file holds do.
pub fn formulas(geometry: Node) -> usize {
    geometry.attribute("prst").and_then(|name| FORMS.get(name)).map_or(0, |form| form.points.len())
}

/// Whether a form may look a little different from the real one: it was only seen square and with
/// its usual numbers, and this one isn't so.
pub fn is_a_guess(geometry: Node, (w, h): (f64, f64)) -> bool {
    let form = geometry.attribute("prst").and_then(|name| FORMS.get(name)).filter(|form| form.square);
    form.is_some_and(|form| {
        let usual = |(name, usual): &(&str, Option<f64>)| usual.is_none() || given(geometry, name, *usual) == *usual;
        (w - h).abs() > w.min(h) / 10.0 || !form.numbers.iter().all(usual)
    })
}

/// Whether a shape is more than its outline: solid, seen from a side, or with a shadow inside. We draw it
/// flat. (One its camera only turns as it lies is drawn so.)
pub fn has_depth(geometry: Node) -> bool {
    let look: Vec<Node> = geometry.parent().into_iter().flat_map(|look| look.descendants()).collect();
    let aslant = |turned: Node| ["lat", "lon"].iter().any(|way| turned.attribute(*way).is_some_and(|by| by != "0"));
    look.iter().any(|node| match node.tag_name().name() {
        "camera" => {
            node.attribute("prst") != Some("orthographicFront")
                || node.children().filter(|turned| named_element(*turned, "rot")).any(aslant)
        }
        "sp3d" => node.attribute("extrusionH").is_some_and(|deep| deep != "0"),
        "innerShdw" => true,
        _ => false,
    })
}

/// A form's points on a shape of this size, with the file's numbers in place of the usual ones.
/// `None` when the file gives one we don't know or can't read.
fn values(form: &'static Form, geometry: Node, (w, h): (f64, f64)) -> Option<Values<'static>> {
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return None;
    }
    let ours = |name: Option<&str>| form.numbers.iter().any(|(known, _)| name == Some(known));
    if !parts(geometry, "avLst").filter(|gd| named_element(*gd, "gd")).all(|gd| ours(gd.attribute("name"))) {
        return None;
    }
    let mut values = Values::new(w, h);
    for (name, usual) in &form.numbers {
        let value = given(geometry, name, *usual)?;
        // How far a star is drawn out to fill its box: other shares were not seen.
        if matches!(*name, "hf" | "vf") && Some(value) != *usual {
            return None;
        }
        values.0.insert(name, Some(value));
    }
    form.points.iter().for_each(|(name, formula)| values.set(name, formula));
    Some(values)
}

/// The outline of a form on a shape of this size. `None` for one we don't have.
pub fn outline(geometry: Node, size: (f64, f64)) -> Option<Outline> {
    let form = FORMS.get(geometry.attribute("prst")?)?;
    let values = values(form, geometry, size)?;
    Outline::new(form.paths.iter().map(|path| path_of(path, &values, size)).collect::<Option<_>>()?)
}

/// The lines words are bent by, for a box of this size: as many for each kind as `warps.txt` says.
/// `None` for a kind we don't have, or numbers we can't read.
pub fn warp(geometry: Node, size: (f64, f64)) -> Option<Outline> {
    let form = WARPS.get(geometry.attribute("prst")?)?;
    let values = values(form, geometry, size)?;
    // Lines to go by are never filled.
    let line = |path: &Vec<&str>| Some(OutlinePath { fill: PathFill::None, ..path_of(path, &values, size)? });
    let lines = Outline::new(form.paths.iter().map(line).collect::<Option<_>>()?)?;
    // (One without any length is left out of an outline, and the rest would not be this form.)
    (lines.paths().len() == form.paths.len()).then_some(lines)
}

/// How many formulas those take.
pub fn warp_formulas(geometry: Node) -> usize {
    geometry.attribute("prst").and_then(|name| WARPS.get(name)).map_or(0, |form| form.points.len())
}

/// Whether words run along the lines of that, and don't fill the room between them.
pub fn is_a_warp_to_run_along(geometry: Node) -> bool {
    geometry.attribute("prst").and_then(|name| WARPS.get(name)).is_some_and(|form| form.paths.len() % 2 == 1)
}

/// Whether we have never seen words bent so, to hold ours against.
pub fn is_an_unseen_warp(geometry: Node) -> bool {
    geometry.attribute("prst").and_then(|name| WARPS.get(name)).is_none_or(|form| form.unseen)
}

/// How far in from each side (left, top, right, bottom) the words of a form stand, on a shape of
/// this size.
pub fn words(geometry: Node, (w, h): (f64, f64)) -> Option<[f64; 4]> {
    let form = FORMS.get(geometry.attribute("prst")?)?;
    let values = values(form, geometry, (w, h))?;
    let [left, top, right, bottom] = form.words?.map(|side| values.of(side));
    let sides = [left?, top?, w - right?, h - bottom?].map(|side| side.max(0.0));
    (sides[0] + sides[2] < w && sides[1] + sides[3] < h).then_some(sides)
}

/// One path of a form.
fn path_of(path: &[&str], values: &Values, size: (f64, f64)) -> Option<OutlinePath> {
    let mut words = path.iter().copied().peekable();
    let (mut pen, mut fill, mut line) = (Pen::new(size), PathFill::Own, true);
    let mut step = "";
    while let Some(word) = words.peek().copied() {
        if step.is_empty() || matches!(word, "M" | "L" | "C" | "Q" | "A" | "Z") {
            (step, _) = (word, words.next());
        }
        let mut next = || words.next().and_then(|word| values.of(word));
        let mut point = || Some((next()?, next()?));
        match step {
            "M" => pen.go(point()?),
            "L" => pen.line(point()?),
            "C" => pen.curve(point()?, point()?, point()?),
            "Q" => pen.bend(point()?, point()?),
            "A" => {
                let ((rx, ry), (from, sweep)) = (point()?, point()?);
                pen.arc((rx.abs(), ry.abs()), from, sweep);
            }
            "Z" => pen.close(),
            // Before the first step: the path's own measure, how it is filled, and whether it is drawn round.
            "size" => pen = Pen::new(point()?),
            "nofill" => fill = PathFill::None,
            "noline" => line = false,
            "lighten" => fill = PathFill::Lighter,
            "lightenLess" => fill = PathFill::SlightlyLighter,
            "darken" => fill = PathFill::Darker,
            "darkenLess" => fill = PathFill::SlightlyDarker,
            _ => return None,
        }
        if !matches!(step, "M" | "L" | "C" | "Q" | "A") {
            step = "";
        }
    }
    Some(OutlinePath { steps: pen.steps, fill, line })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sp_model::OutlineStep;

    /// What `work` finds for a form of this name with these numbers.
    fn with<T>(name: &str, set: &[(&str, f64)], work: impl Fn(Node) -> T) -> T {
        let set: String = set.iter().map(|(n, v)| format!(r#"<a:gd name="{n}" fmla="val {v}"/>"#)).collect();
        let text = format!(r#"<a:prstGeom xmlns:a="urn:a" prst="{name}"><a:avLst>{set}</a:avLst></a:prstGeom>"#);
        work(roxmltree::Document::parse(&text).unwrap().root_element())
    }

    /// Numbers for those of a form the file has to give.
    fn needed(form: &Form) -> Vec<(&'static str, f64)> {
        let some = |name: &str| if name == "adj2" { 300_000.0 } else { 5_000.0 };
        form.numbers.iter().filter(|(_, usual)| usual.is_none()).map(|(name, _)| (*name, some(name))).collect()
    }

    #[test]
    fn every_form_is_drawn_and_has_room_for_words() {
        assert!(FORMS.len() > 100, "{}", FORMS.len());
        for (name, form) in FORMS.iter() {
            for size in [(100.0, 100.0), (300.0, 100.0), (100.0, 300.0)] {
                let set = needed(form);
                let drawn = with(name, &set, |node| outline(node, size)).unwrap_or_else(|| panic!("{name} {size:?}"));
                assert_eq!(drawn.paths().len(), form.paths.len(), "{name}");
                assert!(
                    form.words.is_some() && with(name, &set, |node| words(node, size)).is_some(),
                    "{name} {size:?}"
                );
                let worked_out = with(name, &set, |node| values(form, node, size)).unwrap();
                let nothing = form.points.iter().find(|(point, _)| worked_out.of(point).is_none());
                assert!(nothing.is_none(), "{name}: {nothing:?}");
            }
        }
    }

    /// Each way of bending words has lines of some length to go by, that start and end inside the box.
    #[test]
    fn every_warp_has_its_lines() {
        assert_eq!(WARPS.len(), 40);
        for (name, form) in WARPS.iter() {
            for size in [(100.0, 100.0), (300.0, 100.0), (100.0, 300.0)] {
                let lines = with(name, &[], |node| warp(node, size)).unwrap_or_else(|| panic!("{name}"));
                assert_eq!(
                    (lines.paths().len(), lines.paths().len() % 2 == 1),
                    (form.paths.len(), ["textArchUp", "textArchDown", "textCircle", "textButton"].contains(name)),
                    "{name}"
                );
                for path in lines.paths() {
                    assert!(path.fill == PathFill::None && path.steps.len() < 20, "{name}");
                    let ends = [path.steps.first(), path.steps.last()].map(|step| match step {
                        Some(OutlineStep::Move(at) | OutlineStep::Line(at) | OutlineStep::Curve(.., at)) => *at,
                        other => panic!("{name}: {other:?}"),
                    });
                    assert!(ends.iter().flatten().all(|v| (-0.001..1.001).contains(v)), "{name}: {ends:?}");
                }
                let worked_out = with(name, &[], |node| values(form, node, size)).unwrap();
                let nothing = form.points.iter().find(|(point, _)| worked_out.of(point).is_none());
                assert!(nothing.is_none(), "{name}: {nothing:?}");
            }
            for number in [-1e300, -5e9, 0.0, 30_000.0, 21_599_999.0, 1e300] {
                let set: Vec<_> = form.numbers.iter().map(|(name, _)| (*name, number)).collect();
                let lines = with(name, &set, |node| warp(node, (100.0, 50.0)));
                assert!(lines.is_none_or(|lines| lines.paths().iter().all(|path| path.steps.len() < 20)), "{name}");
            }
        }
        assert!(with("textSpiral", &[], |node| warp(node, (100.0, 100.0))).is_none());
        assert!(with("textPlain", &[("adj9", 1.0)], |node| warp(node, (100.0, 100.0))).is_none());
    }

    /// An arch is the part of the box's ellipse over (or under) the angle its number says, from left to
    /// right; a circle goes round from there.
    #[test]
    fn arches_go_from_their_angle_to_the_other_side() {
        let ends = |name: &str, degrees: f64| {
            let lines = with(name, &[("adj", degrees * 60_000.0)], |node| warp(node, (200.0, 100.0))).unwrap();
            let steps = &lines.paths()[0].steps;
            let at = |step: &OutlineStep| match *step {
                OutlineStep::Move(at) | OutlineStep::Line(at) | OutlineStep::Curve(.., at) => at,
                OutlineStep::Close => panic!("closed"),
            };
            let lowest = steps.iter().map(|step| at(step)[1]).fold(0.0, f32::max);
            (at(&steps[0]), at(steps.last().unwrap()), lowest)
        };
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 0.001 && (a[1] - b[1]).abs() < 0.001;
        let (from, to, lowest) = ends("textArchUp", 180.0);
        assert!(near(from, [0.0, 0.5]) && near(to, [1.0, 0.5]) && lowest < 0.501, "{from:?} {to:?} {lowest}");
        let (from, to, lowest) = ends("textArchUp", 225.0);
        assert!(
            near(from, [0.146_45, 0.146_45]) && near(to, [0.853_55, 0.146_45]) && lowest < 0.147,
            "{from:?} {to:?}"
        );
        let (from, to, lowest) = ends("textArchDown", 0.0);
        assert!(near(from, [0.0, 0.5]) && near(to, [1.0, 0.5]) && lowest > 0.999, "{from:?} {to:?} {lowest}");
        let (from, to, lowest) = ends("textCircle", 270.0);
        assert!(near(from, [0.5, 0.0]) && near(to, [0.5, 1.0]) && lowest > 0.999, "{from:?} {to:?} {lowest}");
        let (from, to, _) = ends("textCircle", 180.0);
        assert!(near(from, [0.0, 0.5]) && near(to, [0.0, 0.5]), "all the way round: {from:?} {to:?}");
    }

    #[test]
    fn any_numbers_give_an_outline_or_none() {
        let numbers = [-1e300, -5e9, 0.0, 50_000.0, 21_600_000.0, 1e300];
        for name in FORMS.keys() {
            for size in [(1e-300, 1.0), (1.0, 1e300), (1e12, 1e12), (f64::NAN, 1.0), (0.0, 5.0)] {
                for (a, b) in numbers.into_iter().flat_map(|a| numbers.map(|b| (a, b))) {
                    let of = |(at, (name, _)): (usize, &(&'static str, _))| (*name, if at % 2 == 0 { a } else { b });
                    let set: Vec<_> = FORMS[name].numbers.iter().enumerate().map(of).collect();
                    let drawn = with(name, &set, |node| outline(node, size));
                    let steps =
                        drawn.iter().flat_map(|drawn| drawn.paths()).map(|path| path.steps.len()).sum::<usize>();
                    assert!(steps < 300, "{name} {size:?} {set:?}: {steps}");
                    let inside = with(name, &set, |node| words(node, size)).unwrap_or_default();
                    assert!(inside.iter().all(|side| side.is_finite() && *side >= 0.0), "{name} {size:?} {set:?}");
                }
            }
        }
    }

    /// A number a form doesn't have is one we don't understand.
    #[test]
    fn a_number_we_do_not_know_draws_nothing() {
        let square = (100.0, 100.0);
        assert!(with("chevron", &[("adj", 30_000.0)], |node| outline(node, square)).is_some());
        assert!(with("chevron", &[("adj7", 30_000.0)], |node| outline(node, square)).is_none());
        assert!(with("star6", &[("hf", 100_000.0)], |node| outline(node, square)).is_none());
        assert!(!has("swooshArrow") && !has(""));
    }

    /// The tail of a speech bubble ends where its numbers say, from its middle, out of the side they
    /// point to.
    #[test]
    fn a_bubbles_tail_follows_its_numbers() {
        for name in ["wedgeRectCallout", "wedgeRoundRectCallout", "wedgeEllipseCallout"] {
            for (x, y) in [(-0.2, 0.8), (0.3, -0.9), (0.9, 0.2), (-1.4, -0.1)] {
                let set = [("adj1", x * 100_000.0), ("adj2", y * 100_000.0)];
                let drawn = with(name, &set, |node| outline(node, (300.0, 100.0))).unwrap();
                let tail = |step: &OutlineStep| match *step {
                    OutlineStep::Move([a, b]) | OutlineStep::Line([a, b]) => {
                        (f64::from(a) - 0.5 - x).abs() < 1e-4 && (f64::from(b) - 0.5 - y).abs() < 1e-4
                    }
                    _ => false,
                };
                assert!(drawn.paths()[0].steps.iter().any(tail), "{name} {x} {y}");
            }
        }
    }

    /// The words of an arrow stand on its shaft, and those of a sheet with a corner folded above it.
    #[test]
    fn words_stand_inside_their_form() {
        let near = |found: Option<[f64; 4]>, sides: [f64; 4]| {
            let found = found.unwrap();
            assert!(found.iter().zip(sides).all(|(a, b)| (a - b).abs() < 0.1), "{found:?}, not {sides:?}");
        };
        near(with("leftArrow", &[], |node| words(node, (200.0, 100.0))), [25.0, 25.0, 0.0, 25.0]);
        near(with("foldedCorner", &[("adj", 20_000.0)], |node| words(node, (200.0, 100.0))), [0.0, 0.0, 0.0, 20.0]);
        near(with("chevron", &[], |node| words(node, (200.0, 100.0))), [50.0, 0.0, 50.0, 0.0]);
        assert_eq!(with("swooshArrow", &[], |node| words(node, (200.0, 100.0))), None);
    }

    #[test]
    fn a_form_only_seen_square_is_a_guess_elsewhere() {
        let guess = |name, set: &[(&str, f64)], size| with(name, set, |node| is_a_guess(node, size));
        assert!(!guess("sun", &[], (100.0, 100.0)) && guess("sun", &[], (200.0, 100.0)));
        assert!(guess("sun", &[("adj", 30_000.0)], (100.0, 100.0)));
        assert!(!guess("chevron", &[("adj", 30_000.0)], (200.0, 100.0)));
        assert!(!guess("circularArrow", &[("adj1", 4687.0)], (100.0, 100.0)));
    }
}
