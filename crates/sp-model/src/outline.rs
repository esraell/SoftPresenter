//! An outline of any form for an object: lines and curves a shape is drawn with in place of one of
//! the shapes the editor offers ([`crate::Shape`]).
//!
//! It comes from files that aren't trusted (an imported presentation, a song pack, a room's
//! message), so there is one way to make one, [`Outline::new`], and reading a file goes through the
//! same checks: every number is finite and within [`Outline::MOST_REACH`], every piece starts
//! somewhere, and there are at most [`Outline::MOST_STEPS`] steps. What fails them is no outline,
//! never a song that doesn't open.

use std::fmt::Write as _;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// One step of an outline. Each point is a share of the object's box, (0, 0) its top left corner
/// and (1, 1) its bottom right, so the outline grows and stretches with the box. A point may lie
/// outside the box, as a speech bubble's tail does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OutlineStep {
    /// Starts a new piece here.
    Move([f32; 2]),
    /// A straight line to here.
    Line([f32; 2]),
    /// A curve (a cubic Bézier): its two control points, then where it ends.
    Curve([f32; 2], [f32; 2], [f32; 2]),
    /// Back to where the piece started.
    Close,
}

/// How a path of an outline is filled, going by the object's own fill, so that one colour chosen
/// for the object colours every side of a cube or a can.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathFill {
    /// Not filled: a line only.
    None,
    /// As the object is.
    #[default]
    Own,
    Lighter,
    SlightlyLighter,
    Darker,
    SlightlyDarker,
}

/// One path of an outline, drawn over those before it. A piece of it inside another is a hole.
#[derive(Clone, Debug, PartialEq)]
pub struct OutlinePath {
    pub steps: Vec<OutlineStep>,
    pub fill: PathFill,
    /// Whether the object's line (`Object::stroke`) is drawn along it.
    pub line: bool,
}

/// The paths an object is drawn with, the first at the bottom. Saved as
/// `{"paths":[{"path":"M0 0L1 0.5Z","fill":"darker","line":false}]}`: `M`, `L`, `C` and `Z` are
/// the steps, and a `fill` or `line` that is as usual isn't written.
///
/// A copy shares the paths with the first, as slides are copied for each step of Undo and each
/// time they are drawn.
#[derive(Clone, Debug)]
pub struct Outline(Arc<[OutlinePath]>);

impl PartialEq for Outline {
    fn eq(&self, other: &Outline) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

impl Outline {
    /// The most paths of one outline, and the most steps of all of them together.
    pub const MOST_PATHS: usize = 256;
    pub const MOST_STEPS: usize = 10_000;
    /// How far from the box's corner a point may lie, in boxes.
    pub const MOST_REACH: f32 = 10_000.0;

    /// An outline of these paths, its points rounded to a hundred-thousandth of the box (a
    /// fiftieth of a slide unit across a whole slide). Paths that draw nothing are left out.
    /// `None` when none is left, when there is more than an outline holds, when a point isn't a
    /// number or lies too far away, or when a path draws before it starts anywhere.
    pub fn new(paths: Vec<OutlinePath>) -> Option<Outline> {
        let rounded = |v: f32| ((f64::from(v) * 1e5).round() / 1e5) as f32;
        Outline::sound(paths.into_iter().map(Some), rounded)
    }

    pub fn paths(&self) -> &[OutlinePath] {
        &self.0
    }

    /// The paths checked and put in order, stopping at the first that is no path.
    fn sound(paths: impl Iterator<Item = Option<OutlinePath>>, as_kept: impl Fn(f32) -> f32) -> Option<Outline> {
        let kept = |[x, y]: [f32; 2]| {
            // (Adding 0 makes a minus zero a plain one.)
            let near = |v: f32| (v.is_finite() && v.abs() <= Outline::MOST_REACH).then(|| as_kept(v) + 0.0);
            Some([near(x)?, near(y)?])
        };
        let (mut sound, mut count) = (Vec::new(), 0);
        for path in paths {
            let path = path?;
            let mut steps = Vec::new();
            // Where the piece begins, and whether it has been begun: a piece is written once
            // something is drawn from there.
            let (mut start, mut begun) = (None, false);
            for step in path.steps {
                let step = match step {
                    OutlineStep::Move(to) => {
                        (start, begun) = (Some(kept(to)?), false);
                        continue;
                    }
                    OutlineStep::Close if !begun => continue,
                    OutlineStep::Close => OutlineStep::Close,
                    OutlineStep::Line(to) => OutlineStep::Line(kept(to)?),
                    OutlineStep::Curve(a, b, to) => OutlineStep::Curve(kept(a)?, kept(b)?, kept(to)?),
                };
                if !begun {
                    steps.push(OutlineStep::Move(start?));
                }
                steps.push(step);
                begun = step != OutlineStep::Close;
                if count + steps.len() > Outline::MOST_STEPS {
                    return None;
                }
            }
            if steps.is_empty() || (path.fill == PathFill::None && !path.line) {
                continue;
            }
            count += steps.len();
            sound.push(OutlinePath { steps, ..path });
            if sound.len() > Outline::MOST_PATHS {
                return None;
            }
        }
        (!sound.is_empty()).then(|| Outline(sound.into()))
    }

    /// Reads an object's outline from a file. One that isn't sound, or that only a newer version
    /// knows, is none: the object is drawn as its plain shape, and the rest of the song opens.
    pub(crate) fn lenient<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Outline>, D::Error> {
        let raw = serde_json::Value::deserialize(from)?;
        let paths = raw.get("paths").and_then(serde_json::Value::as_array);
        Ok(paths.and_then(|paths| Outline::sound(paths.iter().map(read_path), |v| v)))
    }
}

/// A path as it is saved.
#[derive(Serialize)]
struct SavedPath {
    path: String,
    #[serde(skip_serializing_if = "is_own")]
    fill: PathFill,
    #[serde(skip_serializing_if = "Clone::clone")]
    line: bool,
}

fn is_own(fill: &PathFill) -> bool {
    *fill == PathFill::Own
}

impl Serialize for Outline {
    fn serialize<S: serde::Serializer>(&self, into: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Saved {
            paths: Vec<SavedPath>,
        }
        let saved = |path: &OutlinePath| SavedPath { path: write_steps(&path.steps), fill: path.fill, line: path.line };
        Saved { paths: self.0.iter().map(saved).collect() }.serialize(into)
    }
}

fn read_path(saved: &serde_json::Value) -> Option<OutlinePath> {
    Some(OutlinePath {
        steps: read_steps(saved.get("path")?.as_str()?)?,
        // A fill only a newer version knows is the object's own.
        fill: saved.get("fill").and_then(|fill| PathFill::deserialize(fill).ok()).unwrap_or_default(),
        line: saved.get("line").and_then(serde_json::Value::as_bool).unwrap_or(true),
    })
}

fn write_steps(steps: &[OutlineStep]) -> String {
    let mut text = String::new();
    let mut put = |letter: char, points: &[[f32; 2]]| {
        text.push(letter);
        for (n, [x, y]) in points.iter().enumerate() {
            // Writing to a String can't fail. A number is written with as many digits as it needs
            // to be read back the same.
            let _ = write!(text, "{}{x} {y}", if n > 0 { " " } else { "" });
        }
    };
    for step in steps {
        match *step {
            OutlineStep::Move(to) => put('M', &[to]),
            OutlineStep::Line(to) => put('L', &[to]),
            OutlineStep::Curve(a, b, to) => put('C', &[a, b, to]),
            OutlineStep::Close => put('Z', &[]),
        }
    }
    text
}

fn read_steps(text: &str) -> Option<Vec<OutlineStep>> {
    let mut steps = Vec::new();
    let mut rest = text.trim();
    while let Some(letter) = rest.chars().next() {
        let after = &rest[letter.len_utf8()..];
        let end = after.find(['M', 'L', 'C', 'Z']).unwrap_or(after.len());
        let mut numbers = after[..end].split_ascii_whitespace().map(|number| number.parse::<f32>().ok());
        let mut point = || Some([numbers.next()??, numbers.next()??]);
        steps.push(match letter {
            'M' => OutlineStep::Move(point()?),
            'L' => OutlineStep::Line(point()?),
            'C' => OutlineStep::Curve(point()?, point()?, point()?),
            'Z' => OutlineStep::Close,
            _ => return None,
        });
        if numbers.next().is_some() || steps.len() > Outline::MOST_STEPS {
            return None;
        }
        rest = &after[end..];
    }
    Some(steps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Object, ObjectKind, Presentation, Shape};
    use OutlineStep::{Close, Curve, Line, Move};

    fn path(steps: &[OutlineStep]) -> OutlinePath {
        OutlinePath { steps: steps.to_vec(), fill: PathFill::Own, line: true }
    }

    fn bubble() -> Outline {
        let body = [
            Move([0.0, 0.0]),
            Line([1.0, 0.0]),
            Curve([1.2, 0.3], [1.2, 1.0 / 3.0], [1.0, 0.7]),
            Line([-0.25, 1.5]),
            Close,
        ];
        let shade = OutlinePath { fill: PathFill::SlightlyDarker, line: false, ..path(&body[..3]) };
        let edge = OutlinePath { fill: PathFill::None, ..path(&[Move([0.0, 1.0]), Line([1.0, 1.0])]) };
        Outline::new(vec![path(&body), shade, edge]).unwrap()
    }

    fn song(outline: Option<Outline>) -> Presentation {
        let mut song = crate::parse_song_text("Shapes", "One\n\nTwo\n");
        let mut shape = Object::shape(Shape::Rectangle);
        (shape.id, shape.outline) = (crate::Uuid::from_u128(5), outline);
        song.groups[0].slides[0].objects.insert(0, shape);
        song
    }

    /// The first object of a song read from a file whose outline is `outline`.
    fn read(outline: &str) -> Object {
        let text = crate::to_json(&song(None)).replacen(
            r#""kind": "shape""#,
            &format!(r#""outline": {outline}, "kind": "shape""#),
            1,
        );
        let song = crate::from_json(&text).expect("the song opens whatever its outline is");
        assert_eq!(song.slides().count(), 2);
        song.groups[0].slides[0].objects[0].clone()
    }

    fn read_d(d: &str) -> Option<Outline> {
        read(&serde_json::json!({ "paths": [{ "path": d }] }).to_string()).outline
    }

    #[test]
    fn an_outline_is_saved_with_its_object_and_read_back_the_same() {
        let with = song(Some(bubble()));
        let text = crate::to_json(&with);
        assert!(text.contains(r#""path": "M0 0L1 0C1.2 0.3 1.2 0.33333 1 0.7L-0.25 1.5Z""#), "{text}");
        assert!(text.contains(r#""fill": "slightly_darker""#) && text.contains(r#""line": false"#));
        assert_eq!(text.matches(r#""fill": "own""#).count() + text.matches(r#""line": true"#).count(), 0);
        let back = crate::from_json(&text).unwrap();
        assert_eq!(back, with);
        assert_eq!(crate::to_json(&back), text);
        // Numbers of every size come back to the last bit.
        let far = [1e-5_f32, 0.1, 83.886_07, 100.123_46, 9999.999, -10_000.0, -0.0];
        let steps: Vec<_> = far.iter().map(|&v| Move([v, v])).flat_map(|at| [at, Line([0.5, 0.5])]).collect();
        let far = Outline::new(vec![path(&steps)]).unwrap();
        let saved = serde_json::to_string(&far).unwrap();
        assert_eq!(read(&saved).outline, Some(far));
    }

    /// An older version reads the file (it takes version 1) and looks past the one field it doesn't
    /// know: everything else is as in a song whose shape has no outline.
    #[test]
    fn an_outline_adds_one_field_and_nothing_else_to_the_file() {
        let value = |outline| serde_json::from_str::<serde_json::Value>(&crate::to_json(&song(outline))).unwrap();
        let (mut with, mut without) = (value(Some(bubble())), value(None));
        assert_eq!(with["version"], 1);
        let object = with.pointer_mut("/groups/0/slides/0/objects/0").unwrap().as_object_mut().unwrap();
        assert!(object.remove("outline").is_some());
        // (Each song made has ids of its own.)
        for song in [&mut with, &mut without] {
            forget_ids(song);
        }
        assert_eq!(with, without);
        assert!(!without.to_string().contains("outline"));
    }

    fn forget_ids(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(fields) => {
                fields.remove("id");
                fields.values_mut().for_each(forget_ids);
            }
            serde_json::Value::Array(values) => values.iter_mut().for_each(forget_ids),
            _ => {}
        }
    }

    #[test]
    fn a_damaged_outline_is_none_and_the_song_still_opens() {
        assert!(read_d("M0 0L1 1").is_some());
        for bad in [
            "L1 1",
            "Z",
            "",
            "M0 0",
            "M0 0L1",
            "M0 0L1 1 1",
            "M0 0L1 x",
            "M0 0Q1 1 2 2",
            "M0 0LNaN 1",
            "M0 0Linf 1",
            "M0 0L1e39 1",
            "M0 0L10001 1",
            "M0 0C1 1 1 1 1",
            "é",
            "M0 0L1 1é",
            "0 0L1 1",
        ] {
            assert_eq!(read_d(bad), None, "{bad:?}");
        }
        for bad in ["null", "5", "\"M0 0L1 1\"", "[]", "{}", r#"{"paths":5}"#, r#"{"paths":[]}"#, r#"{"paths":[5]}"#] {
            assert_eq!(read(bad).outline, None, "{bad}");
        }
        let read = read(r#"{"paths":[{"path":"M0 0L1 1","fill":"sparkling","line":"wavy","glow":3}],"future":1}"#);
        assert_eq!(read.outline, Outline::new(vec![path(&[Move([0.0, 0.0]), Line([1.0, 1.0])])]));
        assert_eq!(read.kind, ObjectKind::Shape { shape: Shape::Rectangle, corner: None });
    }

    #[test]
    fn only_sound_outlines_are_made() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, -10_001.0] {
            for steps in [
                [Move([bad, 0.0]), Line([1.0, 1.0])],
                [Move([0.0, 0.0]), Line([1.0, bad])],
                [Move([0.0, 0.0]), Curve([0.0, 0.0], [bad, 0.0], [1.0, 1.0])],
            ] {
                assert_eq!(Outline::new(vec![path(&steps)]), None, "{steps:?}");
            }
        }
        assert_eq!(Outline::new(Vec::new()), None);
        assert_eq!(Outline::new(vec![path(&[Line([1.0, 1.0])])]), None, "it starts nowhere");
        // What draws nothing is left out.
        let line = path(&[Move([0.0, 0.0]), Line([1.0, 1.0])]);
        let unseen = OutlinePath { fill: PathFill::None, line: false, ..line.clone() };
        let spots = path(&[Move([0.5, 0.5]), Close, Move([0.1, 0.1])]);
        assert_eq!(Outline::new(vec![unseen.clone(), spots.clone()]), None);
        assert_eq!(Outline::new(vec![unseen, line.clone(), spots]).unwrap().paths(), [line]);
        // What is drawn after a piece is closed goes on from where that piece started.
        let (a, b, c) = ([0.1, 0.2], [0.5, 0.5], [0.9, 0.2]);
        let on = Outline::new(vec![path(&[Move(a), Line(b), Close, Line(c)])]).unwrap();
        assert_eq!(on.paths()[0].steps, [Move(a), Line(b), Close, Move(a), Line(c)]);
    }

    #[test]
    fn an_outline_holds_only_so_much() {
        let zigzag = |steps: usize| {
            let mut all = vec![Move([0.0, 0.0])];
            all.resize(steps, Line([1.0, 1.0]));
            path(&all)
        };
        let most = Outline::new(vec![zigzag(Outline::MOST_STEPS / 2), zigzag(Outline::MOST_STEPS / 2)]).unwrap();
        assert_eq!(read(&serde_json::to_string(&most).unwrap()).outline, Some(most));
        assert_eq!(Outline::new(vec![zigzag(Outline::MOST_STEPS / 2), zigzag(Outline::MOST_STEPS / 2 + 1)]), None);
        assert_eq!(read_d(&format!("M0 0{}", "L1 1".repeat(Outline::MOST_STEPS))), None);
        assert!(Outline::new(vec![zigzag(2); Outline::MOST_PATHS]).is_some());
        assert_eq!(Outline::new(vec![zigzag(2); Outline::MOST_PATHS + 1]), None);
    }
}
