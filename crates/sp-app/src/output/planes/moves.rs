//! The one object that moves alone on its slide, on a display's plane of its own.
//!
//! The slide without the object, the object, and what lies over it are painted once each. Each step then
//! says where the object's plane lies, by whole pixels, and how solid it is; no pixel is touched. Over a
//! video the slide without the object is on a plane above the video's, and there is none left for what
//! lies over the object: a slide with something there is painted at each step, as is one whose object is
//! larger than the display with its shadow.

use std::time::Instant;

use sp_kms::plan::FirstStep;
use sp_model::{BuildClock, OneOnItsWay, SLIDE_WIDTH, SlideRect};
use sp_render::vello::Scene;
use sp_render::vello::kurbo::{Affine, Rect};
use sp_render::vello::peniko::{Fill, Mix};
use sp_render::{Around, Pixels};

use super::super::{For, Frame, Onto, Output, Part, Steady, Why};
use super::{Uuid, live_alpha, refused};

/// What a display's planes show of a slide with one object that moves.
pub(in super::super) struct Moves {
    /// What lies under the object, over a video when `over` has one.
    slide: Pixels,
    under: Scene,
    over: Option<Steady>,
    /// The object alone, and what lies over it.
    object: (Pixels, Scene),
    above: Option<(Pixels, Scene)>,
    /// Where the object's picture has its frame, and how many of the display's pixels go to one of the
    /// slide's units.
    painted: SlideRect,
    scale: f64,
    size: (u32, u32),
    /// Its pictures are in buffers of the display's: each step from now on only says where they lie.
    pub(super) placed: bool,
}

impl Moves {
    pub(super) fn over(&self) -> Option<&Steady> {
        self.over.as_ref()
    }

    /// How far the object is from where its picture has it, with its frame at `place`.
    pub(super) fn by(&self, place: SlideRect) -> (i32, i32) {
        let pixels = |to: f32, from: f32| ((f64::from(to) - f64::from(from)) * self.scale).round() as i32;
        (pixels(place.x, self.painted.x), pixels(place.y, self.painted.y))
    }

    /// How it was drawn, for the log.
    pub(super) fn words(&self) -> &'static str {
        match (&self.over, &self.above) {
            (Some(_), _) => "by a plane of its own, over the slide's and the video's",
            (None, Some(_)) => "by a plane of its own, between two of the slide's",
            (None, None) => "by a plane of its own, over the slide's",
        }
    }

    /// The same step as a scene to paint.
    pub(in super::super) fn scene(&self, by: (i32, i32), shows: f32) -> Scene {
        let mut scene = self.under.clone();
        let whole = Rect::new(0.0, 0.0, f64::from(self.size.0), f64::from(self.size.1));
        scene.push_layer(Fill::NonZero, Mix::Normal, shows.clamp(0.0, 1.0), Affine::IDENTITY, &whole);
        scene.append(&self.object.1, Some(Affine::translate((f64::from(by.0), f64::from(by.1)))));
        scene.pop_layer();
        if let Some((_, above)) = &self.above {
            scene.append(above, None);
        }
        scene
    }

    /// The same step as pixels.
    fn mixed(&self, by: (i32, i32), shows: f32) -> Option<Pixels> {
        let (w, h) = (u16::try_from(self.size.0).ok()?, u16::try_from(self.size.1).ok()?);
        Some(Pixels::filled(w, h, |into| {
            into.copy_from_slice(self.slide.bytes());
            sp_kms::plan::lay_moved(into, self.object.0.bytes(), self.size, by, super::plane_alpha(shows));
            if let Some((above, _)) = &self.above {
                sp_kms::plan::lay_moved(into, above.bytes(), self.size, (0, 0), sp_kms::plan::SOLID);
            }
        }))
    }
}

/// What a screen shows of a move cut short: a fade from it starts with these pixels, where painting them
/// again would hold its first step back.
pub(in super::super) struct LeftMove {
    id: Uuid,
    size: (u32, u32),
    kept: Kept,
}

enum Kept {
    Mixed(Pixels),
    /// (Mixed only when a fade does start.)
    At(Box<Moves>, (i32, i32), f32),
}

impl LeftMove {
    pub(in super::super) fn is_of(&self, id: Uuid, size: (u32, u32)) -> bool {
        (self.id, self.size) == (id, size)
    }

    pub(in super::super) fn pixels(self) -> Option<Pixels> {
        match self.kept {
            Kept::Mixed(mixed) => Some(mixed),
            Kept::At(moves, by, shows) => moves.mixed(by, shows),
        }
    }
}

impl Output {
    /// The pictures of an object that moves, painted once each; `None` when the display's planes can't
    /// show it so, or the painter left one of them to the GPU.
    pub(super) fn moves_of(
        &mut self,
        index: usize,
        frame: &Frame,
        clock: BuildClock,
        over_video: bool,
        one: &OneOnItsWay,
    ) -> Option<Moves> {
        let target = &self.targets[index];
        let Onto::Planes(planes) = &target.onto else { return None };
        if !planes.screen.shows_moved(false, over_video) {
            return None;
        }
        let (id, w, h) = (target.id, target.wide(), target.high());
        let area = self.placement_of(id).slide_area(w, h);
        let whole = (0.0, 0.0, f64::from(w), f64::from(h));
        if [area.0 - whole.0, area.1 - whole.1, area.2 - whole.2, area.3 - whole.3].iter().any(|off| off.abs() > 0.01) {
            return None;
        }
        let scale = f64::from(w) / f64::from(SLIDE_WIDTH);
        // Painted where it comes to rest, or, for one that leaves, where it sets off: there the whole
        // slide takes its place, or gives way to it, with the very same pixels.
        let (end, stays) = one.stands(BuildClock::settled(clock.step));
        let sets_off = BuildClock { since_on: Some(0.0), since_step: 0.0, ..clock };
        let rest = if stays > 0.0 { end } else { one.stands(sets_off).0 };

        self.build_side = Some((clock, true));
        self.say_laid_out(w, h);
        let building = self.held.scene_begins();
        let moving = one.id();
        let parts = self.show_with(id, frame, |fonts, layers, theme| {
            let slide = layers.slide?;
            let object = slide.objects.iter().find(|object| object.id == moving)?;
            let (reach, margin) = sp_render::object_reach(object, rest);
            let inside = |from: f32, length: f32, most: u32| {
                let [from, length, margin] = [from, length, margin.unwrap_or(0.0)].map(|side| f64::from(side) * scale);
                shift_inside(from, length, f64::from(most), margin)
            };
            let shift = (inside(reach.x, reach.w, w)?, inside(reach.y, reach.h, h)?);
            let moved = |at: f32, by: i32| (f64::from(at) + f64::from(by) / scale) as f32;
            let painted = SlideRect { x: moved(rest.x, shift.0), y: moved(rest.y, shift.1), ..rest };
            let alone = sp_render::build_object(fonts, slide, (moving, painted), theme, w, h)?;
            let under = sp_render::build_layers_around(fonts, layers, Around::Under(moving), theme, w, h);
            let above = sp_render::build_layers_around(fonts, layers, Around::Over(moving), theme, w, h);
            Some((painted, margin == Some(0.0), under, alone, above))
        });
        self.held.scene_built(building, For::Screen(id));
        let (painted, bare, under, alone, above) = parts?;
        let nothing_above = sp_render::shows_nothing(&above, true);
        let Onto::Planes(planes) = &self.targets[index].onto else { return None };
        if !planes.screen.shows_moved(!nothing_above, over_video) {
            return None;
        }

        let painting = Instant::now();
        let object = self.painter.paint_pixels_clear(&alone, w, h)?;
        // (What reaches the edge of its picture may go on beside it, unless it is known to end there.)
        if !bare && reaches_edge(object.bytes(), w as usize) {
            return None;
        }
        let above = match nothing_above {
            true => None,
            false => Some((self.painter.paint_pixels_clear(&above, w, h)?, above)),
        };
        let (slide, under, over) = if over_video {
            self.build_side = Some((clock, false));
            let kept = self.split_side(For::Window(id), id, frame, w, h)?;
            (self.painter.over_pixels(&kept.side)?, kept.side.scene().clone(), Some(kept))
        } else {
            (self.painter.paint_pixels(&under, w, h)?, under, None)
        };
        self.held.since(Part::Paint, For::Window(id), painting);
        Some(Moves { slide, under, over, object: (object, alone), above, painted, scale, size: (w, h), placed: false })
    }

    /// Shows a step of an object that moves; why not, when the planes can't.
    pub(super) fn moved_on_planes(
        &mut self,
        index: usize,
        moves: &Moves,
        by: (i32, i32),
        shows: f32,
    ) -> Result<std::io::Result<()>, &'static str> {
        let video = match &moves.over {
            Some(kept) => Some((self.video_for_plane(index, &kept.under)?, live_alpha(self.frame.video.as_ref()))),
            None => None,
        };
        let target = &mut self.targets[index];
        let id = target.id;
        let Onto::Planes(planes) = &mut target.onto else { return Err("it is a window") };
        let showing = Instant::now();
        let (slide, object) = (moves.slide.held(), moves.object.0.held());
        let above = moves.above.as_ref().map(|(above, _)| (above, above.held()));
        let moved = sp_kms::Moved {
            slide: sp_kms::Pixels { bytes: moves.slide.bytes(), held: &slide },
            object: sp_kms::Pixels { bytes: moves.object.0.bytes(), held: &object },
            by,
            alpha: super::plane_alpha(shows),
            above: above.as_ref().map(|(above, held)| sp_kms::Pixels { bytes: above.bytes(), held }),
        };
        let shown = planes.screen.show_moved(video, moved);
        self.held.since(Part::Present, For::Window(id), showing);
        // (A refusal here says nothing of the video's own plane.)
        let took_none = matches!(&shown, Err(e) if refused(e) == Why::Refused);
        let Some((video, _)) = video.filter(|_| !took_none) else { return Ok(shown) };
        self.picture_reached(index);
        self.video_shown(index, shown, &moves.slide, video.placed)
    }

    /// Something else is drawn while an object moves. Over a video, the slide as the screen shows it now
    /// is kept as the one over it, for a fade to the next slide to start from. With a picture over the
    /// object, the screen is first shown what it shows as one picture: three of its buffers are in use
    /// till then, and a fade needs two. Without a video such a fade starts from these pixels too
    /// ([`LeftMove`]).
    pub(super) fn leave_moves(&mut self, id: Uuid, moves: Moves, by: (i32, i32), shows: f32) {
        let size = moves.size;
        if moves.over.is_none() && moves.above.is_none() {
            self.left_move = Some(LeftMove { id, size, kept: Kept::At(Box::new(moves), by, shows) });
            return;
        }
        let Some(mixed) = moves.mixed(by, shows) else { return };
        if let Some(kept) = moves.over {
            let Some(under) = kept.side.under().cloned() else { return };
            return self.keep_mixed(kept, under, &mixed);
        }
        if let Some(index) = self.targets.iter().position(|target| target.id == id) {
            // (Refused, it goes on showing what it does, and the drawing that follows is tried by itself.)
            self.show_as_one(index, &mixed);
        }
        self.left_move = Some(LeftMove { id, size, kept: Kept::Mixed(mixed) });
    }

    /// While the display has no buffers yet for the pictures of an object that moves: what it shows (a
    /// fade's two, or another object's) leaves too few, or is about to go. The step is then shown as one
    /// picture, which lets go of the others. Whether it was; `None` once the planes can have it, or when
    /// they are asked though they will refuse: it is painted then.
    pub(super) fn before_its_planes(
        &mut self,
        index: usize,
        moves: &Moves,
        by: (i32, i32),
        shows: f32,
    ) -> Option<bool> {
        let Onto::Planes(planes) = &self.targets[index].onto else { return None };
        match planes.screen.first_step(2 + usize::from(moves.above.is_some()), moves.over.is_none()) {
            FirstStep::Planes => None,
            // (Refused, it is tried by the planes, and painted if they refuse it too.)
            FirstStep::OnePicture => {
                let mixed = moves.mixed(by, shows)?;
                self.show_as_one(index, &mixed).then_some(true)
            }
            FirstStep::Later => Some(false),
        }
    }

    /// Shows such a step in one buffer of the display's. False when it was refused.
    fn show_as_one(&mut self, index: usize, mixed: &Pixels) -> bool {
        let Onto::Planes(planes) = &mut self.targets[index].onto else { return false };
        let held = mixed.held();
        planes.screen.show(sp_kms::Pixels { bytes: mixed.bytes(), held: &held }).is_ok()
    }
}

/// By how many whole pixels something `length` long that begins at `from` is moved to lie inside a display
/// `most` long, with `margin` on both sides of it. `None` when it is too large for that.
fn shift_inside(from: f64, length: f64, most: f64, margin: f64) -> Option<i32> {
    // (Less than anyone can see of a pixel's edge.)
    const LOOSE: f64 = 0.02;
    let (first, last) = (margin, most - margin - length);
    let shift = if from < first - LOOSE {
        (first - LOOSE - from).ceil()
    } else if from > last + LOOSE {
        (last + LOOSE - from).floor()
    } else {
        0.0
    };
    let at = from + shift;
    (at >= first - LOOSE && at <= last + LOOSE).then_some(shift as i32)
}

/// Whether anything is drawn in the outermost pixels of a picture `wide` pixels wide.
fn reaches_edge(bytes: &[u8], wide: usize) -> bool {
    let pixels = bytes.as_chunks::<4>().0;
    let drawn = |pixel: &[u8; 4]| pixel[3] != 0;
    let mut rows = pixels.chunks(wide.max(1));
    let ends = |row: &[[u8; 4]]| row.first().is_some_and(drawn) || row.last().is_some_and(drawn);
    rows.clone().any(ends) || rows.next().into_iter().chain(rows.last()).any(|row| row.iter().any(drawn))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_object_is_painted_whole_a_whole_number_of_pixels_from_its_place() {
        // Where it is, when all of it is on the display; a picture as large as the display too.
        assert_eq!(shift_inside(100.4, 300.0, 1920.0, 20.0), Some(0));
        assert_eq!(shift_inside(0.0, 1920.0, 1920.0, 0.0), Some(0));
        assert_eq!(shift_inside(0.001, 1920.0, 1920.0, 0.0), Some(0));
        // It ends partly off the display, or its shadow would: just as far in as it must be.
        assert_eq!(shift_inside(-150.5, 300.0, 1920.0, 0.0), Some(151));
        assert_eq!(shift_inside(1800.25, 300.0, 1920.0, 0.0), Some(-181));
        assert_eq!(shift_inside(5.0, 300.0, 1920.0, 20.0), Some(15));
        // Too large for the display, or with its shadow, or with no whole pixel that would do.
        assert_eq!(shift_inside(0.0, 1921.0, 1920.0, 0.0), None);
        assert_eq!(shift_inside(0.0, 1900.0, 1920.0, 20.0), None);
        assert_eq!(shift_inside(0.4, 1920.0, 1920.0, 0.0), None);
    }

    #[test]
    fn what_is_drawn_at_the_edge_of_a_picture_is_found() {
        let (w, h) = (5, 4);
        let drawn = |x: usize, y: usize| {
            let mut bytes = vec![0; w * h * 4];
            bytes[(y * w + x) * 4 + 3] = 1;
            reaches_edge(&bytes, w)
        };
        assert!(!reaches_edge(&vec![0; w * h * 4], w));
        for (y, x) in (0..h).flat_map(|y| (0..w).map(move |x| (y, x))) {
            assert_eq!(drawn(x, y), x == 0 || y == 0 || x == w - 1 || y == h - 1, "{x}, {y}");
        }
    }
}
