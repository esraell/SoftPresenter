//! What a gradient has beyond its two colours: more of them on the way, and a place it runs from.
//!
//! Only imported presentations have these. They come from files that aren't trusted, so there is
//! one way to make each ([`GradientStops::new`], [`GradientPath::new`]), and reading a saved file
//! goes through the same checks: what isn't sound is left out, never a song that doesn't open.
//!
//! The first and the last colour stay where they always were (the fill it runs from and
//! [`Gradient::to`]), so a version from before these draws the gradient of the two.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::{Gradient, GradientKind, Rgba};

/// A colour on the way from the first to the last.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GradientStop {
    /// Where it is reached: 0 is where the gradient starts, 1 where it ends.
    pub at: f32,
    pub color: Rgba,
}

/// The colours between the first and the last, in order. Two at one place are a hard edge. Few
/// gradients have any, and each slide and style has room for a gradient, so they are kept apart
/// from it, and a copy shares them. (A `Vec` in there keeps this one pointer wide.)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GradientStops(Option<Arc<Vec<GradientStop>>>);

impl GradientStops {
    /// The most there are between the first colour and the last: two more than can be set by hand
    /// where presentations are made.
    pub const MOST: usize = 12;

    /// These, put in order, without those whose place is none. Of too many, some spread evenly.
    pub fn new(stops: impl IntoIterator<Item = GradientStop>) -> GradientStops {
        let mut sound: Vec<_> = stops.into_iter().filter(|stop| (0.0..=1.0).contains(&stop.at)).collect();
        sound.sort_by(|a, b| a.at.total_cmp(&b.at));
        let many = sound.len();
        if many > GradientStops::MOST {
            sound = (0..GradientStops::MOST).map(|nth| sound[nth * (many - 1) / (GradientStops::MOST - 1)]).collect();
        }
        GradientStops((!sound.is_empty()).then(|| Arc::new(sound)))
    }
}

impl std::ops::Deref for GradientStops {
    type Target = [GradientStop];

    fn deref(&self) -> &[GradientStop] {
        self.0.as_deref().map_or(&[], Vec::as_slice)
    }
}

impl Serialize for GradientStops {
    fn serialize<S: serde::Serializer>(&self, into: S) -> Result<S::Ok, S::Error> {
        (**self).serialize(into)
    }
}

/// Reads the stops of a saved gradient; one that is none is left out.
pub(crate) fn lenient_stops<'de, D: serde::Deserializer<'de>>(from: D) -> Result<GradientStops, D::Error> {
    let raw = serde_json::Value::deserialize(from)?;
    let each = raw.as_array().into_iter().flatten();
    Ok(GradientStops::new(each.filter_map(|stop| GradientStop::deserialize(stop).ok())))
}

/// What the colours of a gradient lie along, out from where it starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GradientForm {
    Circle,
    Rectangle,
}

/// Where a radial gradient runs from and to, when that isn't its box from the middle out. Both are
/// a left, top, right and bottom as shares of the box: 0 is its left or top, 1 its right or bottom.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GradientPath {
    pub form: GradientForm,
    /// What has the first colour, often one point. It may lie outside the box.
    pub from: [f32; 4],
    /// Where the last colour is reached: at these sides for a rectangle, at the corner furthest
    /// from the middle of `from` for a circle.
    pub to: [f32; 4],
}

impl GradientPath {
    /// The farthest a side lies from the box's corner, in boxes.
    pub const MOST_REACH: f32 = 1_000.0;

    /// `None` where a side is no number or too far away, or lies past the one across.
    pub fn new(form: GradientForm, from: [f32; 4], to: [f32; 4]) -> Option<GradientPath> {
        let near = from.iter().chain(&to).all(|side| side.abs() <= GradientPath::MOST_REACH);
        let sound = |[left, top, right, bottom]: [f32; 4]| left <= right && top <= bottom;
        (near && sound(from) && sound(to) && to[0] < to[2] && to[1] < to[3]).then_some(GradientPath { form, from, to })
    }
}

/// Reads the path of a saved gradient; one that isn't sound, or that only a newer version knows,
/// is none.
pub(crate) fn lenient_path<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Box<GradientPath>>, D::Error> {
    let raw = serde_json::Value::deserialize(from)?;
    let read = GradientPath::deserialize(raw).ok();
    Ok(read.and_then(|path| GradientPath::new(path.form, path.from, path.to)).map(Box::new))
}

impl Gradient {
    /// The gradient through these colours, each with its place from 0 to 1, and the colour it runs
    /// from. `None` without a colour.
    pub fn through(kind: GradientKind, angle: f32, colours: &[(f32, Rgba)]) -> Option<(Rgba, Gradient)> {
        let mut stops: Vec<_> = colours
            .iter()
            .filter(|(at, _)| at.is_finite())
            .map(|(at, color)| GradientStop { at: at.clamp(0.0, 1.0), color: *color })
            .collect();
        stops.sort_by(|a, b| a.at.total_cmp(&b.at));
        let (first, last) = (*stops.first()?, *stops.last()?);
        // (One that begins later has its first colour up to there, and one that ends sooner its last.)
        if first.at == 0.0 {
            stops.remove(0);
        }
        if last.at == 1.0 {
            stops.pop();
        }
        let stops = GradientStops::new(stops);
        Some((first.color, Gradient { kind, to: last.color, angle, stops, path: None, smooth: false }))
    }

    /// All its colours in order, each with its place, from `from` to its last.
    pub fn colours(&self, from: Rgba) -> impl Iterator<Item = (f32, Rgba)> + '_ {
        let between = self.stops.iter().map(|stop| (stop.at, stop.color));
        std::iter::once((0.0, from)).chain(between).chain(std::iter::once((1.0, self.to)))
    }

    /// The colour at a place on its way; past an end, that end's.
    pub fn colour_at(&self, from: Rgba, place: f32) -> Rgba {
        let mut before = (0.0, from);
        for next in self.colours(from) {
            if place < next.0 {
                let share = ((place - before.0) / (next.0 - before.0)).clamp(0.0, 1.0);
                return self.between(before.1, next.1, share);
            }
            before = next;
        }
        self.to
    }

    /// The colour a share of the way from one of its colours to the next.
    fn between(&self, a: Rgba, b: Rgba, share: f32) -> Rgba {
        let share = if self.smooth { share * share * (3.0 - 2.0 * share) } else { share };
        let plain = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * share).round() as u8;
        let mix = |a: u8, b: u8| {
            let (from, to) = (light(a), light(b));
            if self.smooth { shown(from + (to - from) * share) } else { plain(a, b) }
        };
        Rgba { r: mix(a.r, b.r), g: mix(a.g, b.g), b: mix(a.b, b.b), a: plain(a.a, b.a) }
    }

    /// The colours to draw it with, each with its place, mixed evenly from one to the next: its own,
    /// and on a smooth one those between them.
    pub fn drawn(&self, from: Rgba) -> Vec<(f32, Rgba)> {
        const PIECES: usize = 12;
        let own: Vec<_> = self.colours(from).collect();
        if !self.smooth {
            return own;
        }
        let mut all = vec![own[0]];
        for pair in own.windows(2) {
            let ((start, a), (end, b)) = (pair[0], pair[1]);
            let share = |nth: usize| nth as f32 / PIECES as f32;
            all.extend((1..PIECES).map(|nth| (start + (end - start) * share(nth), self.between(a, b, share(nth)))));
            all.push((end, b));
        }
        all
    }

    /// The part of it from one place to another, either of which may lie past its ends, as a
    /// gradient of its own.
    pub fn part(&self, from: Rgba, first: f32, last: f32) -> (Rgba, Gradient) {
        let long = last - first;
        let within = self.drawn(from).into_iter().map(|(at, color)| GradientStop { at: (at - first) / long, color });
        let stops = GradientStops::new(within.filter(|stop| stop.at > 0.0 && stop.at < 1.0));
        (self.colour_at(from, first), Gradient { to: self.colour_at(from, last), stops, smooth: false, ..self.clone() })
    }

    /// The same with each of its colours changed.
    pub fn coloured(&self, change: impl Fn(Rgba) -> Rgba) -> Gradient {
        let stops = self.stops.iter().map(|stop| GradientStop { color: change(stop.color), ..*stop });
        Gradient { to: change(self.to), stops: GradientStops::new(stops), ..self.clone() }
    }
}

/// How much light a colour's channel stands for, from 0 to 1.
fn light(channel: u8) -> f32 {
    let c = f32::from(channel) / 255.0;
    if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// The channel that shows this much light.
fn shown(light: f32) -> u8 {
    let c = if light <= 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 };
    (c * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgba = Rgba::rgb(255, 0, 0);
    const GREEN: Rgba = Rgba::rgb(0, 255, 0);
    const BLUE: Rgba = Rgba::rgb(0, 0, 255);

    /// Two colours are written as they were before there were more, and more beside them.
    #[test]
    fn a_gradient_of_two_colours_is_saved_as_before_and_more_colours_beside_them() {
        let two = Gradient { kind: GradientKind::Linear, to: BLUE, angle: 45.0, ..Gradient::default() };
        let saved = r#"{"kind":"linear","to":{"r":0,"g":0,"b":255,"a":255},"angle":45.0}"#;
        assert_eq!(serde_json::to_string(&two).unwrap(), saved);
        assert_eq!(serde_json::from_str::<Gradient>(saved).unwrap(), two);
        assert_eq!(Gradient::through(GradientKind::Linear, 45.0, &[(1.0, BLUE), (0.0, RED)]), Some((RED, two)));

        let (from, mut four) =
            Gradient::through(GradientKind::Radial, 0.0, &[(0.2, RED), (0.5, GREEN), (1.0, BLUE)]).unwrap();
        four.path = GradientPath::new(GradientForm::Circle, [0.5, -0.8, 0.5, -0.8], [0.0, 0.0, 1.0, 1.0]).map(Box::new);
        assert_eq!((from, four.to, four.stops.len()), (RED, BLUE, 2));
        let saved = serde_json::to_value(&four).unwrap();
        assert_eq!(serde_json::from_value::<Gradient>(saved).unwrap(), four);
    }

    /// Every object and text style has room for a gradient, with one or without.
    #[test]
    fn a_gradient_takes_little_room_where_there_is_none() {
        assert!(size_of::<Gradient>() <= 32, "{}", size_of::<Gradient>());
        println!(
            "gradient {}, text style {}, object {}, span style {}",
            size_of::<Gradient>(),
            size_of::<crate::TextStyle>(),
            size_of::<crate::Object>(),
            size_of::<crate::SpanStyle>()
        );
    }

    /// A file somebody else made: what isn't sound is left out, and the rest stays.
    #[test]
    fn a_gradient_holds_no_more_than_it_may_and_nothing_that_is_no_place() {
        let read = |more: &str| {
            let text = format!(r#"{{"kind":"linear","to":{{"r":0,"g":0,"b":255,"a":255}},"angle":0.0,{more}}}"#);
            serde_json::from_str::<Gradient>(&text).unwrap()
        };
        let stop = |at: &str| format!(r#"{{"at":{at},"color":{{"r":1,"g":2,"b":3,"a":4}}}}"#);
        let stops = |all: &[String]| read(&format!(r#""stops":[{}]"#, all.join(",")));
        assert_eq!(stops(&[stop("0.5"), stop("7"), stop("null"), "3".to_owned(), stop("-1")]).stops.len(), 1);
        let many: Vec<String> = (0..500).map(|n| stop(&(f64::from(n) / 499.0).to_string())).collect();
        let kept = stops(&many).stops;
        assert_eq!((kept.len(), kept[0].at, kept[GradientStops::MOST - 1].at), (GradientStops::MOST, 0.0, 1.0));
        assert_eq!(read(r#""stops":"many""#).stops.len(), 0);
        for path in [
            r#"{"form":"star","from":[0,0,1,1],"to":[0,0,1,1]}"#,
            r#"{"form":"circle","from":[0,0,1],"to":[0,0,1,1]}"#,
            r#"{"form":"circle","from":[0.5,0.5,0.5,0.5],"to":[0,0,0,1]}"#,
            r#"{"form":"circle","from":[0.5,1e30,0.5,1e30],"to":[0,0,1,1]}"#,
            "7",
        ] {
            assert_eq!(read(&format!(r#""path":{path}"#)).path, None, "{path}");
        }
    }

    /// As in the picture PowerPoint keeps in a file with such a background, an eighth further each
    /// time. (Its picture is a JPEG, so not to the very colour.)
    #[test]
    fn a_smooth_gradient_has_the_colours_powerpoint_draws() {
        let to = Rgba::rgb(0, 176, 80);
        let smooth = Gradient { kind: GradientKind::Linear, to, smooth: true, ..Gradient::default() };
        let seen = [(250, 40, 17), (237, 73, 35), (214, 103, 47), (185, 128, 59), (150, 147, 66), (107, 163, 74)];
        for (nth, (r, g, b)) in (1u8..).zip(seen) {
            let made = smooth.colour_at(RED, f32::from(nth) / 8.0);
            let off = [(made.r, r), (made.g, g), (made.b, b)].map(|(a, b): (u8, u8)| a.abs_diff(b));
            assert!(off.iter().all(|off| *off <= 6), "{nth}: {made:?} for {:?}", (r, g, b));
        }
        let drawn = smooth.drawn(RED);
        assert_eq!((drawn.len(), drawn[0], drawn[12]), (13, (0.0, RED), (1.0, to)));
        assert_eq!(drawn[6].1, smooth.colour_at(RED, 0.5));
        // A part of it is drawn with the colours it has there.
        let (first, part) = smooth.part(RED, 0.25, 0.75);
        assert_eq!((first, part.smooth), (smooth.colour_at(RED, 0.25), false));
        assert_eq!(part.colour_at(first, 0.5), smooth.colour_at(RED, 0.5));
        // It is saved, and one that isn't is saved as before.
        let saved = serde_json::to_value(&smooth).unwrap();
        assert_eq!(serde_json::from_value::<Gradient>(saved).unwrap(), smooth);
    }

    #[test]
    fn a_part_of_a_gradient_has_the_colours_it_has_there() {
        let (from, all) =
            Gradient::through(GradientKind::Linear, 0.0, &[(0.0, RED), (0.5, GREEN), (1.0, BLUE)]).unwrap();
        let (first, part) = all.part(from, 0.25, 0.75);
        assert_eq!((first, part.to), (Rgba::rgb(128, 128, 0), Rgba::rgb(0, 128, 128)));
        assert_eq!(part.stops.to_vec(), [GradientStop { at: 0.5, color: GREEN }]);
        // One that reaches past both ends keeps the ends' colours there.
        let (first, part) = all.part(from, -1.0, 2.0);
        let places: Vec<f32> = part.stops.iter().map(|stop| (stop.at * 100.0).round()).collect();
        assert_eq!((first, part.to, places), (RED, BLUE, vec![33.0, 50.0, 67.0]));
    }
}
