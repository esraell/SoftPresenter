//! Colours an effect lays over a shape's picture (`fillOverlay`), as some of PowerPoint's own
//! themes have them.

use image::RgbaImage;

use super::*;

/// Colours multiplied over a picture that shows this solid.
pub(super) struct Over {
    opacity: f32,
    from: Rgba,
    gradient: Option<Gradient>,
}

impl Over {
    /// Lays them over a picture as large as the box. The colours show on their own as far as the
    /// picture is clear, so both together are as solid as either makes them.
    pub(super) fn lay(&self, picture: &mut RgbaImage) {
        /// How many colours a gradient is laid in: more than a channel has.
        const STEPS: usize = 1024;
        let colours: Vec<Rgba> = match &self.gradient {
            Some(gradient) => (0..=STEPS).map(|at| gradient.colour_at(self.from, at as f32 / STEPS as f32)).collect(),
            None => vec![self.from; STEPS + 1],
        };
        let (wide, high) = (picture.width() as f32, picture.height() as f32);
        let (down, across) = self.gradient.as_ref().map_or(0.0, |gradient| gradient.angle).to_radians().sin_cos();
        let long = (wide * across.abs() + high * down.abs()).max(1.0);
        for (x, y, dot) in picture.enumerate_pixels_mut() {
            let away = (x as f32 + 0.5 - wide / 2.0) * across + (y as f32 + 0.5 - high / 2.0) * down;
            let over = colours[((away / long + 0.5).clamp(0.0, 1.0) * STEPS as f32).round() as usize];
            let (above, below) = (f32::from(over.a) / 255.0, f32::from(dot[3]) / 255.0 * self.opacity);
            let solid = above + below - above * below;
            for (part, over) in dot.0.iter_mut().zip([over.r, over.g, over.b]) {
                let (under, over) = (f32::from(*part), f32::from(over));
                let mixed =
                    above * (1.0 - below) * over + above * below * over * under / 255.0 + (1.0 - above) * below * under;
                *part = (mixed / solid.max(1e-3)).round() as u8;
            }
            dot[3] = (solid * 255.0).round() as u8;
        }
    }

    /// What tells it from another, for the pictures kept.
    pub(super) fn key(&self) -> String {
        format!("{} {:?} {:?}", self.opacity, self.from, self.gradient)
    }
}

/// The effect that lays colours over all of the shape's picture, if it has one.
pub(super) fn overlay_of<'a, 'i>(chain: &[Node<'a, 'i>]) -> Option<Node<'a, 'i>> {
    child(chain.iter().find_map(|n| child(child(*n, "spPr")?, "effectLst"))?, "fillOverlay")
}

impl SlideCx<'_, '_> {
    /// A shape's picture with the colours laid over it, as one picture. The slide is marked where
    /// they can't be, and the picture comes without them.
    pub(super) fn coloured_picture(
        &mut self,
        chain: &[Node],
        name: &str,
        frame: SlideRect,
        path: &str,
        shown: Shown,
    ) -> Option<Object> {
        let overlay = overlay_of(chain);
        let over = overlay.filter(|over| over.attribute("blend") == Some("mult")).and_then(|over| {
            let mut fill = read_fill(over, &self.colours())?;
            fills::turn_to_box(&mut fill, child(over, "gradFill"), frame);
            let (from, gradient) = match fill {
                Fill::Solid(colour) => (colour, None),
                Fill::Gradient(from, gradient) if gradient.kind == GradientKind::Linear => (from, Some(gradient)),
                _ => return None,
            };
            // (Where the picture is clear, whether the colours show isn't known.)
            let full = self.reader.media(path).is_some_and(|(b, _)| has_no_clear_dots(&b));
            (full && !leaves_room(shown.crop) && !picture_colours::clears(&shown.colours)).then_some(Over {
                opacity: shown.opacity,
                from,
                gradient,
            })
        });
        let made = over
            .and_then(|over| self.whole_picture(path, shown.crop, shown.repeated, frame, &shown.colours, Some(&over)));
        if let Some((file, _)) = made {
            let mut object = base_object(name, frame);
            object.kind = ObjectKind::image(file, None, ImageFit::Stretch);
            return Some(object);
        }
        if overlay.is_some() {
            self.flag_colours();
        }
        self.picture_object(name, frame, path, shown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As in the picture PowerPoint keeps: half clear, a picture under solid colours is solid.
    #[test]
    fn colours_over_a_half_clear_picture_are_solid_and_darkened_by_it() {
        let over = |opacity, from, gradient| {
            let mut picture = RgbaImage::from_pixel(100, 10, image::Rgba([128, 255, 0, 255]));
            Over { opacity, from, gradient }.lay(&mut picture);
            [0, 50, 99].map(|x| picture.get_pixel(x, 5).0)
        };
        assert_eq!(over(1.0, Rgba::rgb(200, 100, 50), None)[0], [100, 100, 0, 255]);
        assert_eq!(over(0.5, Rgba::rgb(200, 100, 50), None)[0], [150, 100, 25, 255]);
        let faint = Rgba { a: 0, ..Rgba::WHITE };
        assert_eq!(over(0.5, faint, None)[0], [128, 255, 0, 128]);
        let to = Rgba::rgb(200, 200, 200);
        let run = Gradient { kind: GradientKind::Linear, to, angle: 0.0, ..Gradient::default() };
        let [first, middle, last] = over(1.0, Rgba::BLACK, Some(run)).map(|dot| dot[1]);
        assert!(first < 3 && middle.abs_diff(101) < 3 && last > 197, "{first} {middle} {last}");
    }
}
