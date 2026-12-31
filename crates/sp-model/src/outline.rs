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

impl OutlinePath {
    /// How many letters its steps are saved as.
    pub fn letters(&self) -> usize {
        write_steps(&self.steps).len()
    }

    /// The same path with each of its points moved.
    pub fn moved(&self, to: impl Fn([f32; 2]) -> [f32; 2]) -> OutlinePath {
        let steps = self.steps.iter().map(|step| match *step {
            OutlineStep::Move(at) => OutlineStep::Move(to(at)),
            OutlineStep::Line(at) => OutlineStep::Line(to(at)),
            OutlineStep::Curve(by, then, at) => OutlineStep::Curve(to(by), to(then), to(at)),
            OutlineStep::Close => OutlineStep::Close,
        });
        OutlinePath { steps: steps.collect(), ..*self }
    }
}

/// What is drawn at an end of an open line.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LineEnd {
    pub form: LineEndForm,
    /// How wide and how long it is, in widths of the line.
    pub width: f32,
    pub length: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineEndForm {
    /// A filled arrowhead.
    Triangle,
    /// An arrowhead with its back cut in.
    Barbed,
    /// An arrowhead of two strokes.
    Open,
    Diamond,
    Round,
}

/// How a line, or each dash of it, ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineCap {
    /// Where it ends.
    #[default]
    Flat,
    /// Half its width further on, round or square.
    Round,
    Square,
}

/// How a line turns a corner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineJoin {
    #[default]
    Round,
    /// To a point.
    Miter,
    /// Cut off.
    Bevel,
}

/// How the lines of an outline, or round an object, are drawn, beyond the width and colour of the object's line.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct LineLook {
    /// The lengths drawn and left out, by turns, in widths of the line. None: it is unbroken.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dashes: Vec<f32>,
    /// What each open line begins and ends with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<LineEnd>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<LineEnd>,
    #[serde(skip_serializing_if = "is_usual")]
    pub cap: LineCap,
    #[serde(skip_serializing_if = "is_usual")]
    pub join: LineJoin,
    /// The line runs from its colour through these, over the object's box.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gradient: Option<crate::Gradient>,
}

fn is_usual<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

impl LineEnd {
    /// The widest and longest an end is, in widths of the line.
    pub const MOST: f32 = 100.0;

    fn sound(self) -> bool {
        [self.width, self.length].iter().all(|side| (0.0..=LineEnd::MOST).contains(side))
    }
}

impl LineLook {
    /// The most lengths a dash pattern has, and the longest and (all together) the shortest.
    pub const MOST_DASHES: usize = 16;
    pub const LONGEST_DASH: f32 = 1000.0;
    pub const SHORTEST_PATTERN: f32 = 0.5;

    /// The same without what isn't sound: such a pattern is an unbroken line, such an end none.
    pub(crate) fn sound(mut self) -> LineLook {
        let lengths = self.dashes.iter().all(|length| (0.0..=LineLook::LONGEST_DASH).contains(length));
        // (An uneven count would swap what is drawn and what is left out each time round.)
        if !lengths
            || !self.dashes.len().is_multiple_of(2)
            || self.dashes.len() > LineLook::MOST_DASHES
            || self.dashes.iter().sum::<f32>() < LineLook::SHORTEST_PATTERN
        {
            self.dashes = Vec::new();
        }
        self.start = self.start.filter(|end| end.sound());
        self.end = self.end.filter(|end| end.sound());
        self.gradient = self.gradient.filter(|gradient| gradient.on() && gradient.angle.is_finite());
        self
    }
}

/// The paths an object is drawn with, the first at the bottom. Saved as
/// `{"paths":[{"path":"M0 0L1 0.5Z","fill":"darker","line":false}]}`: `M`, `L`, `C` and `Z` are
/// the steps, and a `fill` or `line` that is as usual isn't written. How its lines are drawn is
/// beside the paths when it isn't as usual: `"look":{"dashes":[4,3],"end":{…}}`.
///
/// A copy shares the paths with the first, as slides are copied for each step of Undo and each
/// time they are drawn.
#[derive(Clone, Debug)]
pub struct Outline {
    paths: Arc<[OutlinePath]>,
    look: Option<Arc<LineLook>>,
    /// The fill of the object it is of, only while that is written or read (see [`crate::Object`]).
    colour: Option<Box<Colour>>,
}

/// An object's fill and gradient.
type Colour = (Option<crate::Rgba>, Option<crate::Gradient>);

impl PartialEq for Outline {
    fn eq(&self, other: &Outline) -> bool {
        (Arc::ptr_eq(&self.paths, &other.paths) || self.paths == other.paths) && self.look == other.look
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
        &self.paths
    }

    /// The same outline with its lines drawn so.
    pub fn with_look(self, look: LineLook) -> Outline {
        let look = look.sound();
        Outline { look: (look != LineLook::default()).then(|| Arc::new(look)), ..self }
    }

    /// How its lines are drawn; `None` for plain ones.
    pub fn look(&self) -> Option<&LineLook> {
        self.look.as_deref()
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
        (!sound.is_empty()).then(|| Outline { paths: sound.into(), look: None, colour: None })
    }

    /// The outline as it is written, with the fill of its object.
    pub(crate) fn written_with(self, colour: Colour) -> Outline {
        Outline { colour: Some(Box::new(colour)), ..self }
    }

    /// The fill it was read with, which is its object's.
    pub(crate) fn take_colour(&mut self) -> Option<Colour> {
        self.colour.take().map(|colour| *colour)
    }

    /// Reads an object's outline from a file. One that isn't sound, or that only a newer version
    /// knows, is none: the object is drawn as its plain shape, and the rest of the song opens.
    pub(crate) fn lenient<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Outline>, D::Error> {
        let raw = serde_json::Value::deserialize(from)?;
        let paths = raw.get("paths").and_then(serde_json::Value::as_array);
        let outline = paths.and_then(|paths| Outline::sound(paths.iter().map(read_path), |v| v));
        let fill = raw.get("fill").and_then(|fill| crate::Rgba::deserialize(fill).ok());
        let gradient = raw.get("gradient").and_then(|gradient| crate::Gradient::deserialize(gradient).ok());
        let colour = (fill, gradient.filter(|gradient| gradient.angle.is_finite()));
        let look = raw.get("look").map(read_look).unwrap_or_default();
        Ok(outline.map(|outline| Outline {
            colour: (colour != (None, None)).then(|| Box::new(colour)),
            ..outline.with_look(look)
        }))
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
        struct Saved<'a> {
            paths: Vec<SavedPath>,
            #[serde(skip_serializing_if = "Option::is_none")]
            look: Option<&'a LineLook>,
            #[serde(skip_serializing_if = "Option::is_none")]
            fill: Option<crate::Rgba>,
            #[serde(skip_serializing_if = "Option::is_none")]
            gradient: Option<crate::Gradient>,
        }
        let saved = |path: &OutlinePath| SavedPath { path: write_steps(&path.steps), fill: path.fill, line: path.line };
        let (fill, gradient) = self.colour.as_deref().cloned().unwrap_or_default();
        Saved { paths: self.paths.iter().map(saved).collect(), look: self.look(), fill, gradient }.serialize(into)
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

/// Each part by itself, so that one a newer version added or changed costs only itself.
fn read_look(saved: &serde_json::Value) -> LineLook {
    let end = |name| saved.get(name).and_then(|end| LineEnd::deserialize(end).ok());
    LineLook {
        dashes: saved.get("dashes").and_then(|dashes| Vec::deserialize(dashes).ok()).unwrap_or_default(),
        start: end("start"),
        end: end("end"),
        cap: saved.get("cap").and_then(|cap| LineCap::deserialize(cap).ok()).unwrap_or_default(),
        join: saved.get("join").and_then(|join| LineJoin::deserialize(join).ok()).unwrap_or_default(),
        gradient: saved.get("gradient").and_then(|gradient| crate::Gradient::deserialize(gradient).ok()),
    }
}

/// Reads the look of the line round an object.
pub(crate) fn lenient_look<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Box<LineLook>>, D::Error> {
    let look = read_look(&serde_json::Value::deserialize(from)?).sound();
    Ok((!is_usual(&look)).then(|| Box::new(look)))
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

    /// The lines words are bent by are saved with them in the same way; damaged ones are none, and the
    /// words stay.
    #[test]
    fn lines_to_bend_words_by_are_saved_and_read_back() {
        let line = OutlinePath {
            fill: PathFill::None,
            ..path(&[Move([0.0, 0.5]), Curve([0.0, 0.1], [1.0, 0.1], [1.0, 0.5])])
        };
        let mut with = song(None);
        let words = with.groups[0].slides[0].objects.last_mut().unwrap();
        assert!(matches!(words.kind, ObjectKind::Text { .. }));
        words.words_along = Outline::new(vec![line]);
        let text = crate::to_json(&with);
        let back = crate::from_json(&text).unwrap();
        assert_eq!((&back, crate::to_json(&back)), (&with, text.clone()));
        let mut damaged: serde_json::Value = serde_json::from_str(&text).unwrap();
        let objects = damaged.pointer_mut("/groups/0/slides/0/objects").unwrap().as_array_mut().unwrap();
        objects.last_mut().unwrap()["words_along"] = "round".into();
        let back = crate::from_json(&damaged.to_string()).unwrap();
        with.groups[0].slides[0].objects.last_mut().unwrap().words_along = None;
        assert_eq!(back, with);
        assert!(!crate::to_json(&with).contains("words_along"));
    }

    /// An older version reads the file (it takes version 1) and looks past the one field it doesn't
    /// know: everything else is as in a song whose shape has neither outline nor fill.
    #[test]
    fn an_outline_adds_one_field_and_nothing_else_to_the_file() {
        let value = |outline| serde_json::from_str::<serde_json::Value>(&crate::to_json(&song(outline))).unwrap();
        let (mut with, mut without) = (value(Some(bubble())), value(None));
        assert_eq!(with["version"], 1);
        let object = with.pointer_mut("/groups/0/slides/0/objects/0").unwrap().as_object_mut().unwrap();
        let outline = object.remove("outline").unwrap();
        let object = without.pointer_mut("/groups/0/slides/0/objects/0").unwrap().as_object_mut().unwrap();
        assert_eq!(object.remove("fill"), Some(outline["fill"].clone()), "the shape's fill stands in the outline");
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

    /// What a version from before outlines sees of an object, and what comes back.
    #[test]
    fn the_fill_of_an_object_with_an_outline_is_written_with_the_outline() {
        let mut flag = Object::shape(Shape::Rectangle);
        flag.outline = Outline::new(vec![path(&[Move([0.0, 0.0]), Line([1.0, 0.5]), Line([0.0, 1.0]), Close])]);
        let (red, blue) = (crate::Rgba::rgb(200, 0, 0), crate::Rgba::rgb(0, 0, 200));
        let gradient =
            crate::Gradient { kind: crate::GradientKind::Linear, to: blue, angle: 45.0, ..Default::default() };
        let read = |saved: &serde_json::Value| serde_json::from_value::<Object>(saved.clone()).unwrap();
        let both = Some(gradient);
        for (fill, gradient) in [(Some(red), both.clone()), (Some(red), None), (None, both.clone()), (None, None)] {
            (flag.fill, flag.gradient) = (fill, gradient);
            let saved = serde_json::to_value(&flag).unwrap();
            assert!(saved.get("fill").is_none() && saved.get("gradient").is_none(), "{saved}");
            assert_eq!(saved["outline"].get("fill").is_some(), fill.is_some());
            let back = read(&saved);
            assert_eq!(back, flag);
            assert_eq!(serde_json::to_string(&back).unwrap(), serde_json::to_string(&flag).unwrap(), "the same text");
        }
        (flag.fill, flag.gradient) = (Some(red), both);
        let saved = serde_json::to_value(&flag).unwrap();
        // A fill of its own as well: chosen in the older version, it counts, and alone.
        let mut chosen = saved.clone();
        chosen["fill"] = serde_json::to_value(blue).unwrap();
        let back = read(&chosen);
        assert_eq!((back.fill, back.gradient, &back.outline), (Some(blue), None, &flag.outline));
        // A damaged outline leaves no filled box.
        let mut damaged = saved.clone();
        damaged["outline"]["paths"] = "none".into();
        let back = read(&damaged);
        assert_eq!((back.fill, back.gradient, back.outline), (None, None, None));
        // A damaged colour is none, and the outline stays.
        for (field, wrong) in [("fill", "red"), ("gradient", "up")] {
            let mut damaged = saved.clone();
            damaged["outline"][field] = wrong.into();
            let back = read(&damaged);
            assert_eq!((back.fill.is_some(), back.gradient.is_some()), (field != "fill", field != "gradient"));
            assert_eq!(back.outline, flag.outline);
        }
        // Without an outline a fill is written where it always was.
        flag.outline = None;
        let saved = serde_json::to_value(&flag).unwrap();
        assert!(saved.get("fill").is_some() && saved.get("gradient").is_some());
        assert_eq!(read(&saved), flag);
    }

    #[test]
    fn how_lines_are_drawn_is_kept_when_it_is_sound() {
        let line = || Outline::new(vec![path(&[Move([0.0, 0.0]), Line([1.0, 1.0])])]).unwrap();
        let arrow = LineEnd { form: LineEndForm::Triangle, width: 3.0, length: 5.0 };
        let look = LineLook { dashes: vec![4.0, 3.0], start: None, end: Some(arrow), ..LineLook::default() };
        let with = line().with_look(look.clone());
        assert_eq!((with.look(), with == line()), (Some(&look), false));
        let saved = serde_json::to_value(&with).unwrap();
        assert_eq!(saved["look"]["end"]["form"], "triangle");
        assert!(saved["look"].get("start").is_none());
        assert_eq!(read(&saved.to_string()).outline, Some(with));
        let plain = line().with_look(LineLook::default());
        assert!(plain.look().is_none() && plain == line());
        assert!(!serde_json::to_string(&plain).unwrap().contains("look"));
        // What isn't sound is left out by itself.
        for dashes in [
            vec![0.0, 0.0],
            vec![0.2, 0.2],
            vec![4.0],
            vec![f32::NAN, 1.0],
            vec![-1.0, 5.0],
            vec![1.0; 18],
            vec![1e9, 1.0],
        ] {
            let kept = line().with_look(LineLook {
                dashes,
                start: Some(arrow),
                end: Some(LineEnd { width: f32::NAN, ..arrow }),
                ..LineLook::default()
            });
            assert_eq!(kept.look(), Some(&LineLook { start: Some(arrow), ..LineLook::default() }));
        }
        let odd = r#"{"paths":[{"path":"M0 0L1 1"}],"look":{"dashes":"many","start":{"form":"feather","width":1,"length":1},
            "end":{"form":"triangle","width":3,"length":5},"cap":"wavy","join":"miter","gradient":7,"glow":1}}"#;
        assert_eq!(
            read(odd).outline.unwrap().look(),
            Some(&LineLook { end: Some(arrow), join: LineJoin::Miter, ..LineLook::default() })
        );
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
