use parley::{Alignment, AlignmentOptions, FontWeight, Layout, LineHeight, PositionedLayoutItem, StyleProperty};
use sp_model::{
    Align, BoxStyle, ImageFit, ImageMask, Keep, Object, ObjectKind, OutlinePath, OutlineStep, ParagraphStyle, PathFill,
    Placing, Rgba, SLIDE_HEIGHT, SLIDE_WIDTH, Scaling, Shadow, Shape, Slide, SlideRect, SpanStyle, TextSpan, Theme,
    Uuid, VAlign,
};
use vello::kurbo::{
    Affine, BezPath, Cap, CircleSegment, Ellipse, Join, ParamCurve as _, ParamCurveArclen as _, PathEl, PathSeg, Rect,
    RoundedRect, Shape as _, Stroke, Vec2,
};
use vello::peniko::{Brush, Color, Fill, Mix};
use vello::{Glyph, Scene};

use crate::{Fonts, LoneMedia, Picture, gradients};

pub(crate) mod bent;
mod columns;
mod word_looks;

/// The colours a span gives its words, carried through the text layout as their brush.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Ink {
    /// None where the words are the box's own colour (or gradient).
    fill: Option<Rgba>,
    /// Behind the words.
    highlight: Option<Rgba>,
}

/// A scene ready to paint, and whether any text did not fit its box.
pub struct Built {
    pub scene: Scene,
    /// True when a box's text was still too tall at its smallest allowed size. The text is
    /// drawn anyway, spilling past its box, because cut-off words are worse than untidy ones.
    pub overflow: bool,
}

/// The largest 16:9 rectangle centred inside a target, as (x, y, width, height) in pixels.
pub fn fit_rect(target_w: u32, target_h: u32) -> (f64, f64, f64, f64) {
    let (tw, th) = (f64::from(target_w), f64::from(target_h));
    let (sw, sh) = (f64::from(SLIDE_WIDTH), f64::from(SLIDE_HEIGHT));
    // Compare by cross-multiplying so exact fits stay exact.
    let (w, h) = if tw * sh <= th * sw { (tw, tw * sh / sw) } else { (th * sw / sh, th) };
    ((tw - w) / 2.0, (th - h) / 2.0, w, h)
}

/// Where a screen's picture goes on what it is drawn on: how the screen shows the slide, and
/// the screen's own shape, where the picture is drawn on something of another shape (the
/// preview in the window, which is 16:9 whatever the screen is). The usual one shows the whole
/// slide, as [`fit_rect`] places it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Placement {
    pub placing: Placing,
    /// The screen's width and height; `None` when the picture is drawn at the screen's own size.
    pub screen: Option<(u32, u32)>,
}

/// A rectangle as (x, y, width, height).
type Area = (f64, f64, f64, f64);

impl Placement {
    /// The same, without what makes no difference: the screen's shape where the slide is whole.
    fn settled(self) -> Placement {
        if self.placing.is_whole() { Placement::default() } else { self }
    }

    /// Where the screen's own edges are inside a target: the whole target, but for a screen that
    /// is filled and drawn on something of another shape, which is as large as fits, in the
    /// middle (with black beside it).
    pub fn screen_area(self, target_w: u32, target_h: u32) -> Area {
        let (tw, th) = (f64::from(target_w), f64::from(target_h));
        let whole = (0.0, 0.0, tw, th);
        let Some((w, h)) = self.screen.filter(|_| !self.placing.is_whole()) else { return whole };
        let (w, h) = (f64::from(w), f64::from(h));
        if w <= 0.0 || h <= 0.0 || w * th == h * tw {
            return whole;
        }
        let scale = (tw / w).min(th / h);
        let (w, h) = (w * scale, h * scale);
        ((tw - w) / 2.0, (th - h) / 2.0, w, h)
    }

    /// Where the slide goes on a target: inside it ([`fit_rect`]), or over all of the screen,
    /// hanging over its edges.
    pub fn slide_area(self, target_w: u32, target_h: u32) -> Area {
        let Placing::Fill(keep) = self.placing else { return fit_rect(target_w, target_h) };
        let screen = self.screen_area(target_w, target_h);
        cover(screen, (f64::from(SLIDE_WIDTH), f64::from(SLIDE_HEIGHT)), (keep, keep))
    }

    /// Where a picture behind the slide goes on a screen that is filled, by the screen's own
    /// shape and not the slide's, which hangs over its edges. One that fills covers all of the
    /// screen, so one made as wide as the screen shows whole; the part kept is the part of the
    /// slide that is kept. One shown whole is as large as fits in the screen, in the middle.
    /// `None` where it is placed on the slide: the slide is shown whole, or it is stretched to it.
    pub fn background_area(self, picture: (u32, u32), fit: ImageFit, target_w: u32, target_h: u32) -> Option<Area> {
        let Placing::Fill(keep) = self.placing else { return None };
        let screen = self.screen_area(target_w, target_h);
        let shape = (f64::from(picture.0), f64::from(picture.1));
        match fit {
            ImageFit::Fill => {}
            ImageFit::Fit => return Some(inside(screen, shape)),
            ImageFit::Stretch => return None,
        }
        // The slide hangs over at the top and bottom of a wider screen, at the sides of a taller
        // one; the other way the picture is in the middle, as it is on the slide.
        let wider = screen.2 * f64::from(SLIDE_HEIGHT) >= screen.3 * f64::from(SLIDE_WIDTH);
        let keep = if wider { (Keep::Middle, keep) } else { (keep, Keep::Middle) };
        Some(cover(screen, shape, keep))
    }
}

/// The smallest rectangle of a shape that covers `over`, keeping the part of it asked for
/// across and down.
fn cover(over: Area, shape: (f64, f64), keep: (Keep, Keep)) -> Area {
    let (x, y, tw, th) = over;
    let (sw, sh) = shape;
    if sw <= 0.0 || sh <= 0.0 {
        return over;
    }
    // As in `fit_rect`: the side that fits is the target's own, to the bit.
    let (w, h) = if tw * sh >= th * sw { (tw, tw * sh / sw) } else { (th * sw / sh, th) };
    (x + (tw - w) * keep.0.share(), y + (th - h) * keep.1.share(), w, h)
}

/// The largest rectangle of a shape inside `place`, in the middle of it.
fn inside(place: Area, shape: (f64, f64)) -> Area {
    let (x, y, tw, th) = place;
    let (sw, sh) = shape;
    if sw <= 0.0 || sh <= 0.0 {
        return place;
    }
    let (w, h) = if tw * sh <= th * sw { (tw, tw * sh / sw) } else { (th * sw / sh, th) };
    (x + (tw - w) / 2.0, y + (th - h) / 2.0, w, h)
}

/// Which side of one object of the slide is drawn, for one that moves on a plane of its own between the
/// two ([`build_layers_around`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Around {
    /// What lies under the slide's object with this id.
    Under(Uuid),
    /// What lies over it: the slide's later objects, and every layer above the slide.
    Over(Uuid),
}

impl Around {
    /// The slide with only its objects on that side.
    fn of(self, slide: &Slide) -> Option<Slide> {
        let (Around::Under(id) | Around::Over(id)) = self;
        let mut slide = slide.clone();
        let at = slide.objects.iter().position(|object| object.id == id)?;
        let other_side = if matches!(self, Around::Under(_)) { at..slide.objects.len() } else { 0..at + 1 };
        for object in &mut slide.objects[other_side] {
            object.hidden = true;
        }
        Some(slide)
    }
}

/// What is on screen, bottom layer first. A layer that is `None` is clear.
#[derive(Clone, Copy, Default)]
pub struct Layers<'a> {
    /// A picture behind the words, placed on the slide as `media_fit` says.
    pub media: Option<&'a Picture>,
    pub ndi_media: Option<&'a str>,
    pub media_fit: ImageFit,
    pub slide: Option<&'a Slide>,
    /// Words over everything else, such as a message. Its objects carry their own places and
    /// looks.
    pub overlay: Option<&'a Slide>,
    /// Seconds since the slide went on screen, for text that scrolls; 0 shows it where it starts.
    pub time: f32,
    /// The colour where nothing is drawn, instead of black.
    pub backdrop: Option<Rgba>,
    /// The picture that stands where the screen would be that colour (the operator's Backdrop),
    /// and how it fills the slide: over the colour, under the theme's colour, the media and
    /// everything else. A theme's own picture covers it, and so does a theme's background
    /// colour, unless that is the plain black a screen is anyway.
    pub backdrop_picture: Option<(&'a Picture, ImageFit)>,
    /// How much of each edge of the slide to cover with the backdrop, in slide units: left, top,
    /// right, bottom. For screens whose edges are cut off or hidden.
    pub mask: [f32; 4],
    /// The Announcements layer: a slide of its own, drawn with its own theme over the slide and
    /// the media, and under the props and the message.
    pub announcement: Option<(&'a Slide, &'a Theme)>,
    /// The waiting screen of a copy that runs its screens only ([`crate::Waiting`]): where a
    /// screen with nothing on it shows it whole, drawn over the whole target, for the target's
    /// own size, where the screen would be its backdrop; where a screen showing something shows
    /// its corner card, that alone, over everything, in the upper part ([`Parts::over`]).
    pub waiting: Option<crate::WaitingShown<'a>>,
    /// How the screen shows the slide, and its shape.
    pub placement: Placement,
}

/// Draws a slide for a target of the given pixel size: black, with the slide fitted inside.
/// `None` draws black only, which is what a cleared layer looks like.
pub fn build_scene(fonts: &mut Fonts, slide: Option<&Slide>, theme: &Theme, target_w: u32, target_h: u32) -> Built {
    build_layers(
        fonts,
        &Layers {
            media_fit: sp_model::ImageFit::Fill,
            media: None,
            ndi_media: None,
            slide,
            overlay: None,
            time: 0.0,
            backdrop: None,
            backdrop_picture: None,
            mask: [0.0; 4],
            announcement: None,
            waiting: None,
            placement: Placement::default(),
        },
        theme,
        target_w,
        target_h,
    )
}

/// Draws every layer for a target of the given pixel size: black, then the media, then the
/// slide's words, all fitted inside the 16:9 slide area.
pub fn build_layers(fonts: &mut Fonts, layers: &Layers, theme: &Theme, target_w: u32, target_h: u32) -> Built {
    let mut scene = Scene::new();
    paint_under(&mut scene, layers, theme, target_w, target_h);
    let overflow = paint_over(&mut scene, fonts, (layers, None), theme, target_w, target_h);
    Built { scene, overflow }
}

/// The layers of [`build_layers`] in two scenes that drawn one after the other make the same
/// picture: `under` is what lies below the slide's own objects (the backdrop, the theme's
/// colour and the media or theme picture), and `over` is everything above it. A fade can keep
/// a picture of `over` and draw `under` live, when the media is a playing video.
pub struct Parts {
    pub under: Scene,
    pub over: Scene,
    pub overflow: bool,
}

/// Whether a scene draws nothing at all. The encoding's own `is_empty` knows only of shapes and
/// pictures: words by themselves are glyph runs, which it does not count.
pub fn draws_nothing(scene: &Scene) -> bool {
    let encoding = scene.encoding();
    encoding.is_empty() && encoding.resources.glyph_runs.is_empty()
}

/// Whether a scene is drawn with this very picture (a moving picture is the same one whatever
/// pixels it has been sent).
pub fn draws_picture(scene: &Scene, picture: &Picture) -> bool {
    use vello::low_level::vello_encoding::Patch;
    let mut patches = scene.encoding().resources.patches.iter();
    patches.any(|patch| matches!(patch, Patch::Image { image, .. } if image.data.id() == picture.image.data.id()))
}

/// Draws every layer as [`build_layers`] does, but in the two parts of [`Parts`].
pub fn build_layer_parts(fonts: &mut Fonts, layers: &Layers, theme: &Theme, target_w: u32, target_h: u32) -> Parts {
    let under = build_under(layers, theme, target_w, target_h);
    let mut over = Scene::new();
    let overflow = paint_over(&mut over, fonts, (layers, None), theme, target_w, target_h);
    Parts { under, over, overflow }
}

/// The layers of [`build_layers`] on one side of an object of the slide: under it, on black as a whole
/// picture is, or over it, on clear.
pub fn build_layers_around(
    fonts: &mut Fonts,
    layers: &Layers,
    around: Around,
    theme: &Theme,
    target_w: u32,
    target_h: u32,
) -> Scene {
    let mut scene = match around {
        Around::Under(_) => build_under(layers, theme, target_w, target_h),
        Around::Over(_) => Scene::new(),
    };
    paint_over(&mut scene, fonts, (layers, Some(around)), theme, target_w, target_h);
    scene
}

/// Only the lower part of [`Parts`].
pub fn build_under(layers: &Layers, theme: &Theme, target_w: u32, target_h: u32) -> Scene {
    let mut scene = Scene::new();
    paint_under(&mut scene, layers, theme, target_w, target_h);
    scene
}

/// What the lower part of a picture ([`Parts::under`]) is drawn from, for a target of a size:
/// two pictures with the same answer have the same lower part, whatever their slides. A fade
/// between two slides kept over a playing video draws that part once for both
/// ([`FadeBlend::draw_over`](crate::FadeBlend::draw_over)), which is right only then.
#[derive(Clone, Debug, PartialEq)]
pub struct UnderOf {
    size: (u32, u32),
    backdrop: Option<Rgba>,
    /// The Backdrop's picture, by the name of its pixels, and how it is fitted.
    backdrop_picture: Option<(u64, ImageFit)>,
    /// The theme's colour, where it is drawn under the media.
    colour: Option<Rgba>,
    /// The live input that is the media, and how it is fitted.
    ndi: Option<(String, ImageFit)>,
    /// The media's picture, by the name of its pixels (a moving picture keeps one name), and
    /// how it is fitted.
    media: Option<(u64, ImageFit)>,
    /// The theme's own picture, shown while there is no media.
    theme_picture: Option<String>,
    /// The waiting screen, by its number.
    waiting: Option<u64>,
    placement: Placement,
}

impl UnderOf {
    /// Whether the media is a live input's picture.
    pub fn is_input(&self) -> bool {
        self.ndi.is_some()
    }

    /// The newest picture of the live input that is the media, and whether it is shown at full
    /// strength; `None` when it has none.
    pub fn input_now(&self) -> Option<(Picture, bool)> {
        let shown = crate::pictures::ndi_shown(&self.ndi.as_ref()?.0);
        let whole = shown.visible >= 1.0;
        shown.picture.map(|picture| (picture, whole))
    }

    /// The lower part as it is while its live input has no picture, where the input's is laid by
    /// one pass ([`UnderOf::lone_media`]): nothing else is there but one colour.
    pub fn without_input(&self) -> Scene {
        let mut scene = Scene::new();
        let whole = Rect::new(0.0, 0.0, f64::from(self.size.0), f64::from(self.size.1));
        let base = self.colour.or(self.backdrop).unwrap_or(Rgba::BLACK);
        scene.fill(Fill::NonZero, Affine::IDENTITY, color(base), None, &whole);
        scene
    }

    /// How the media is fitted, when all that is seen of the lower part is the media, on
    /// black where it leaves any ([`UnderOf::alone_under`]). (The media is then all that need
    /// be shown below the slide, as a video on a display plane of its own is.) `None` for any
    /// other lower part. The media is taken to be solid: a video with clear parts is not asked
    /// about.
    pub fn media_alone(&self) -> Option<ImageFit> {
        let (_, fit) = self.media?;
        (self.ndi.is_none() && self.theme_picture.is_none() && self.alone_under(fit)).then_some(fit)
    }

    /// Whether solid media fitted so would be all that is seen of the lower part, on black
    /// where it leaves any, were it the media: asked before a video starts, of what is shown
    /// then. Media that fills the slide hides the Backdrop's picture and the theme's colour,
    /// which are drawn on the slide only, and the Backdrop's colour too where the slide is the
    /// whole screen; media fitted inside it is alone only on black, with no picture.
    /// (The theme's own picture and an NDI picture that is the media now are not asked about:
    /// the media takes their place.) A see-through screen's backdrop is clear: nothing is drawn
    /// there, and the media is alone on it as on black (beside it a display plane shows
    /// nothing, which is clear to whoever keys the screen).
    pub fn alone_under(&self, fit: ImageFit) -> bool {
        let hides = matches!(fit, ImageFit::Fill | ImageFit::Stretch);
        let (x, y, w, h) = fit_rect(self.size.0, self.size.1);
        // (A slide that fills the screen is over all of it, whatever its edges come to.)
        let whole = !self.placement.placing.is_whole()
            || x < 0.5 && y < 0.5 && w > f64::from(self.size.0) - 0.5 && h > f64::from(self.size.1) - 0.5;
        let bare = plain_black(self.backdrop) || self.backdrop.is_some_and(|colour| colour.a == 0);
        (bare || (hides && whole)) && (hides || (self.backdrop_picture.is_none() && plain_black(self.colour)))
    }

    /// Where the media goes and the one colour under and beside it, when the lower part is no
    /// more than that: a picture of `size` pixels, placed whole, on whole pixels, over one flat
    /// colour. [`MediaPass`](crate::MediaPass) then draws it with no renderer. `None` for any other
    /// lower part: media that hangs over the slide's edges and is cut there, two colours that both
    /// show, a picture under it. A live input's picture and a video may have clear parts, so what is
    /// under them counts even where they cover everything (unlike for [`UnderOf::media_alone`]).
    pub fn lone_media(&self, size: (u32, u32)) -> Option<LoneMedia> {
        if self.theme_picture.is_some() || self.waiting.is_some() || size.0 == 0 || size.1 == 0 {
            return None;
        }
        if self.backdrop_picture.is_some() {
            return None;
        }
        let fit = self.ndi.as_ref().map(|(_, fit)| *fit).or(self.media.map(|(_, fit)| fit))?;
        let (target_w, target_h) = self.size;
        let slide = self.placement.slide_area(target_w, target_h);
        let (area, edges) = match self.placement.background_area(size, fit, target_w, target_h) {
            Some(area) => (area, self.placement.screen_area(target_w, target_h)),
            None => (fitted(slide, size, fit), slide),
        };
        let place = whole_pixels(area)?;
        // (Cut nowhere: the place is inside both the target and what the media is cut to.)
        let (all, inside) = (whole_pixels((0.0, 0.0, f64::from(target_w), f64::from(target_h)))?, whole_pixels(edges));
        let holds = |out: [u32; 4]| {
            place[0] >= out[0]
                && place[1] >= out[1]
                && place[0] + place[2] <= out[0] + out[2]
                && place[1] + place[3] <= out[1] + out[3]
        };
        if !holds(all) || !(inside.is_some_and(holds) || covers(edges, self.size)) {
            return None;
        }
        let under = self.backdrop.unwrap_or(Rgba::BLACK);
        let base = match self.colour {
            // The theme's colour fills the slide: over all of the target, or like what is beside it.
            Some(colour) if colour == under || (colour.a == 255 && covers(slide, self.size)) => colour,
            Some(_) => return None,
            None => under,
        };
        (base.a == 255).then_some(LoneMedia { place, base })
    }
}

/// Whether an area covers a whole target.
fn covers((x, y, w, h): Area, size: (u32, u32)) -> bool {
    x <= NEARLY && y <= NEARLY && x + w >= f64::from(size.0) - NEARLY && y + h >= f64::from(size.1) - NEARLY
}

/// How far from a whole pixel an edge may be and still be on it: a level's worth of the pixel
/// beside it is about four thousandths.
const NEARLY: f64 = 0.002;

/// An area whose edges are all on whole pixels, none of them left of or above the first.
fn whole_pixels((x, y, w, h): Area) -> Option<[u32; 4]> {
    let whole = |edge: f64| {
        let near = edge.round();
        ((edge - near).abs() <= NEARLY && near >= 0.0 && near <= f64::from(u32::MAX)).then_some(near as u32)
    };
    let (left, top, right, bottom) = (whole(x)?, whole(y)?, whole(x + w)?, whole(y + h)?);
    (right > left && bottom > top).then_some([left, top, right - left, bottom - top])
}

/// Where a picture goes on the slide, which is at `slide` on the target ([`draw_fitted`]).
fn fitted(slide: Area, size: (u32, u32), fit: ImageFit) -> Area {
    let shape = (f64::from(size.0), f64::from(size.1));
    match fit {
        ImageFit::Fill => cover(slide, shape, (Keep::Middle, Keep::Middle)),
        ImageFit::Fit => inside(slide, shape),
        ImageFit::Stretch => slide,
    }
}

/// The newest picture of the live input that is these layers' media, while it is shown at full
/// strength: one that fades out, or back in, is the renderer's to draw.
pub fn input_behind(layers: &Layers) -> Option<Picture> {
    let shown = crate::pictures::ndi_shown(layers.ndi_media?);
    shown.picture.filter(|_| shown.visible >= 1.0)
}

/// What [`build_under`] draws these layers' lower part from.
pub fn under_of(layers: &Layers, theme: &Theme, target_w: u32, target_h: u32) -> UnderOf {
    let themed = themed_slide(layers, theme).is_some();
    let ndi = layers.ndi_media.map(|source| (source.to_owned(), layers.media_fit));
    // (The NDI media takes the place of both pictures.)
    let media = layers.media.filter(|_| ndi.is_none()).map(|picture| (picture.image.data.id(), layers.media_fit));
    let theme_picture = theme.background_picture.clone().filter(|_| themed && ndi.is_none() && layers.media.is_none());
    UnderOf {
        size: (target_w, target_h),
        backdrop: layers.backdrop,
        backdrop_picture: layers.backdrop_picture.map(|(picture, fit)| (picture.image.data.id(), fit)),
        colour: theme.background.filter(|_| themed && theme_colour_drawn(layers, theme)),
        ndi,
        media,
        theme_picture,
        // (Its corner card is in the upper part.)
        waiting: layers.waiting.and_then(crate::WaitingShown::whole).map(crate::Waiting::id),
        placement: layers.placement.settled(),
    }
}

/// The slide whose theme's background colour and picture are drawn under it, if they are.
fn themed_slide<'a>(layers: &Layers<'a>, theme: &Theme) -> Option<&'a Slide> {
    layers.slide.filter(|slide| {
        (theme.background.is_some() || theme.background_picture.is_some())
            && theme.template_for(slide).is_none_or(|template| !template.free_form)
    })
}

/// What the Edit view draws behind the slide it is editing, in place of the black a screen has
/// there: one colour, or a checker of two in squares `square` slide units a side. It shows only
/// where the slide is see-through or plain black: a theme's own background colour (other than
/// plain black) or picture is drawn over it, as on a screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EditorBackdrop {
    Colour(Rgba),
    Checker { square: f32, colours: [Rgba; 2] },
}

/// True when a theme's background colour is the plain black a screen is anyway (or it has
/// none): the Edit view's backdrop shows through there.
pub fn plain_black(background: Option<Rgba>) -> bool {
    background.is_none_or(|colour| colour.a == 255 && (colour.r, colour.g, colour.b) == (0, 0, 0))
}

/// Draws every layer as [`build_layers`] does, for the Edit view's picture of the slide being
/// edited: over `backdrop` in place of the black base, and without the theme's background
/// colour where that is plain black. Nothing a screen draws goes through here.
pub fn build_layers_for_editor(
    fonts: &mut Fonts,
    layers: &Layers,
    theme: &Theme,
    backdrop: EditorBackdrop,
    target_w: u32,
    target_h: u32,
) -> Built {
    let mut scene = Scene::new();
    let whole = Rect::new(0.0, 0.0, f64::from(target_w), f64::from(target_h));
    match backdrop {
        EditorBackdrop::Colour(colour) => scene.fill(Fill::NonZero, Affine::IDENTITY, color(colour), None, &whole),
        EditorBackdrop::Checker { square, colours } => {
            scene.fill(Fill::NonZero, Affine::IDENTITY, color(colours[0]), None, &whole);
            let (x, y, w, _) = fit_rect(target_w, target_h);
            let to_target = Affine::translate((x, y)) * Affine::scale(w / f64::from(SLIDE_WIDTH));
            let square = f64::from(square.max(8.0));
            let across = (f64::from(SLIDE_WIDTH) / square).ceil() as usize;
            let down = (f64::from(SLIDE_HEIGHT) / square).ceil() as usize;
            let slide_area = Rect::new(0.0, 0.0, f64::from(SLIDE_WIDTH), f64::from(SLIDE_HEIGHT));
            scene.push_clip_layer(Fill::NonZero, to_target, &slide_area);
            // Every other square in the second colour, as one shape.
            let mut squares = BezPath::new();
            for row in 0..down {
                for column in (row % 2..across).step_by(2) {
                    let (left, top) = (column as f64 * square, row as f64 * square);
                    squares.extend(Rect::new(left, top, left + square, top + square).path_elements(0.1));
                }
            }
            scene.fill(Fill::NonZero, to_target, color(colours[1]), None, &squares);
            scene.pop_layer();
        }
    }
    paint_theme_and_media(&mut scene, layers, theme, !plain_black(theme.background), target_w, target_h);
    let overflow = paint_over(&mut scene, fonts, (layers, None), theme, target_w, target_h);
    Built { scene, overflow }
}

/// The backdrop (the screen's colour, then the Backdrop's picture), the theme's colour under
/// the media, and the media (or the theme's picture).
fn paint_under(scene: &mut Scene, layers: &Layers, theme: &Theme, target_w: u32, target_h: u32) {
    let whole = Rect::new(0.0, 0.0, f64::from(target_w), f64::from(target_h));
    let backdrop = layers.backdrop.map_or(Color::BLACK, color);
    scene.fill(Fill::NonZero, Affine::IDENTITY, backdrop, None, &whole);
    if let Some((picture, fit)) = layers.backdrop_picture {
        draw_background(scene, layers.placement, picture, fit, target_w, target_h);
    }
    // The waiting screen covers all of a screen with nothing on it, for the screen's own size.
    if let Some(waiting) = layers.waiting.and_then(crate::WaitingShown::whole) {
        scene.append(&waiting.scene(target_w, target_h), None);
    }
    paint_theme_and_media(scene, layers, theme, theme_colour_drawn(layers, theme), target_w, target_h);
}

/// Whether a screen draws the theme's background colour under a themed slide: always, but
/// for the plain black a screen is anyway while the Backdrop's picture stands there, which
/// that black would only hide (the words go over the picture, as they go over media).
fn theme_colour_drawn(layers: &Layers, theme: &Theme) -> bool {
    layers.backdrop_picture.is_none() || !plain_black(theme.background)
}

/// A picture over the whole slide, as `fit` says, cut to the slide's edges.
fn draw_fitted(scene: &mut Scene, to_target: Affine, picture: &Picture, fit: ImageFit) {
    let (slide_w, slide_h) = (f64::from(SLIDE_WIDTH), f64::from(SLIDE_HEIGHT));
    let (pic_w, pic_h) = (f64::from(picture.width()), f64::from(picture.height()));
    let (scale_x, scale_y) = match fit {
        ImageFit::Fill => {
            let cover = (slide_w / pic_w).max(slide_h / pic_h);
            (cover, cover)
        }
        ImageFit::Fit => {
            let inside = (slide_w / pic_w).min(slide_h / pic_h);
            (inside, inside)
        }
        ImageFit::Stretch => (slide_w / pic_w, slide_h / pic_h),
    };
    let offset = ((slide_w - pic_w * scale_x) / 2.0, (slide_h - pic_h * scale_y) / 2.0);
    scene.push_clip_layer(Fill::NonZero, to_target, &Rect::new(0.0, 0.0, slide_w, slide_h));
    scene.draw_image(
        &picture.image,
        to_target * Affine::translate(offset) * Affine::scale_non_uniform(scale_x, scale_y),
    );
    scene.pop_layer();
}

/// A picture behind the slide, as `fit` says: on the slide, but on a screen the slide fills by
/// the screen's own shape ([`Placement::background_area`]).
fn draw_background(
    scene: &mut Scene,
    placement: Placement,
    picture: &Picture,
    fit: ImageFit,
    target_w: u32,
    target_h: u32,
) {
    let size = (picture.width(), picture.height());
    let Some((x, y, w, h)) = placement.background_area(size, fit, target_w, target_h) else {
        return draw_fitted(scene, slide_to_target(placement, target_w, target_h), picture, fit);
    };
    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &rect_of(placement.screen_area(target_w, target_h)));
    scene.draw_image(
        &picture.image,
        Affine::translate((x, y)) * Affine::scale_non_uniform(w / f64::from(size.0), h / f64::from(size.1)),
    );
    scene.pop_layer();
}

/// From the slide's units to a target's pixels.
fn slide_to_target(placement: Placement, target_w: u32, target_h: u32) -> Affine {
    let (x, y, w, _) = placement.slide_area(target_w, target_h);
    Affine::translate((x, y)) * Affine::scale(w / f64::from(SLIDE_WIDTH))
}

fn rect_of((x, y, w, h): Area) -> Rect {
    Rect::new(x, y, x + w, y + h)
}

/// The theme's colour under the media (when `colour` says to draw it), and the media (or the
/// theme's picture), over whatever the base is.
fn paint_theme_and_media(
    scene: &mut Scene,
    layers: &Layers,
    theme: &Theme,
    colour: bool,
    target_w: u32,
    target_h: u32,
) {
    let placement = layers.placement;
    let (_, _, w, _) = placement.slide_area(target_w, target_h);
    let to_target = slide_to_target(placement, target_w, target_h);

    let themed_slide = themed_slide(layers, theme);

    // The theme's background colour fills the slide, under the media.
    if let (Some(background), Some(_), true) = (theme.background, themed_slide, colour) {
        let slide_area = Rect::new(0.0, 0.0, f64::from(SLIDE_WIDTH), f64::from(SLIDE_HEIGHT));
        scene.fill(Fill::NonZero, to_target, color(background), None, &slide_area);
    }

    if let Some(source) = layers.ndi_media {
        let shown = crate::pictures::ndi_shown(source);
        let size = shown.picture.as_ref().map(|picture| (picture.width(), picture.height()));
        let place = size.and_then(|size| placement.background_area(size, layers.media_fit, target_w, target_h));
        if let Some((x, y, w, h)) = place {
            // Its place is the picture's own shape, cut to the screen's edges.
            let rect = SlideRect { x: 0.0, y: 0.0, w: w as f32, h: h as f32 };
            let outline = (rect_of(placement.screen_area(target_w, target_h)) - Vec2::new(x, y)).to_path(0.1);
            paint_ndi_picture(scene, Affine::translate((x, y)), shown, layers.media_fit, rect, &outline);
            return;
        }
        let rect = sp_model::WHOLE_SLIDE;
        let outline = Rect::new(0.0, 0.0, f64::from(rect.w), f64::from(rect.h)).to_path(0.1);
        paint_ndi_picture(scene, to_target, shown, layers.media_fit, rect, &outline);
        return;
    }

    // The media, or while none is showing, the theme's own picture behind its slides.
    let theme_picture = match (layers.media, themed_slide, theme.background_picture.as_deref()) {
        (None, Some(_), Some(file)) => crate::pictures::picture_at(file, w),
        _ => None,
    };
    if let Some(picture) = layers.media.or(theme_picture.as_ref()) {
        // The theme's picture always covers the slide; media as it is set to.
        let fit = if layers.media.is_some() { layers.media_fit } else { ImageFit::Fill };
        draw_background(scene, placement, picture, fit, target_w, target_h);
    }
}

/// Everything above the media: the layout's objects, the slide's, the announcement, the props
/// and message, and the covered edges. True when a box's text did not fit.
fn paint_over(
    scene: &mut Scene,
    fonts: &mut Fonts,
    (layers, around): (&Layers, Option<Around>),
    theme: &Theme,
    target_w: u32,
    target_h: u32,
) -> bool {
    let backdrop = layers.backdrop.map_or(Color::BLACK, color);
    let to_target = slide_to_target(layers.placement, target_w, target_h);
    let mut overflow = false;
    let parted = around.zip(layers.slide).and_then(|(around, slide)| around.of(slide));
    if let Some(slide) = parted.as_ref().or(layers.slide) {
        // The layout's own shapes, pictures and videos, behind the slide's words, and those it
        // puts in front of them.
        if let Some(behind) = layout_layer(slide, theme, false).filter(|_| !matches!(around, Some(Around::Over(_)))) {
            draw_objects(scene, fonts, to_target, &behind, theme, layers.time);
        }
        overflow |= draw_objects(scene, fonts, to_target, slide, theme, layers.time).overflow;
        if matches!(around, Some(Around::Under(_))) {
            return overflow;
        }
        if let Some(front) = layout_layer(slide, theme, true) {
            draw_objects(scene, fonts, to_target, &front, theme, layers.time);
        }
    }
    if let Some((announcement, own_theme)) = layers.announcement {
        // Its theme's background covers what is under it, as an announcement takes the screen.
        if let Some(background) = own_theme.background
            && own_theme.template_for(announcement).is_none_or(|template| !template.free_form)
        {
            let slide_area = Rect::new(0.0, 0.0, f64::from(SLIDE_WIDTH), f64::from(SLIDE_HEIGHT));
            scene.fill(Fill::NonZero, to_target, color(background), None, &slide_area);
        }
        if let Some(behind) = layout_layer(announcement, own_theme, false) {
            draw_objects(scene, fonts, to_target, &behind, own_theme, layers.time);
        }
        draw_objects(scene, fonts, to_target, announcement, own_theme, layers.time);
        if let Some(front) = layout_layer(announcement, own_theme, true) {
            draw_objects(scene, fonts, to_target, &front, own_theme, layers.time);
        }
    }
    if let Some(overlay) = layers.overlay {
        draw_objects(scene, fonts, to_target, overlay, theme, layers.time);
    }
    // The covered edges, over everything.
    let [left, top, right, bottom] = layers.mask.map(|edge| f64::from(edge.max(0.0)));
    let (w, h) = (f64::from(SLIDE_WIDTH), f64::from(SLIDE_HEIGHT));
    for edge in [
        Rect::new(0.0, 0.0, left, h),
        Rect::new(0.0, 0.0, w, top),
        Rect::new(w - right, 0.0, w, h),
        Rect::new(0.0, h - bottom, w, h),
    ] {
        if edge.area() > 0.0 {
            scene.fill(Fill::NonZero, to_target, backdrop, None, &edge);
        }
    }
    // Beside a screen drawn on something of another shape: black.
    let screen = rect_of(layers.placement.screen_area(target_w, target_h));
    let target = Rect::new(0.0, 0.0, f64::from(target_w), f64::from(target_h));
    for beside in [
        Rect::new(0.0, 0.0, screen.x0, target.y1),
        Rect::new(screen.x1, 0.0, target.x1, target.y1),
        Rect::new(0.0, 0.0, target.x1, screen.y0),
        Rect::new(0.0, screen.y1, target.x1, target.y1),
    ] {
        if beside.area() > 0.0 {
            scene.fill(Fill::NonZero, Affine::IDENTITY, Color::BLACK, None, &beside);
        }
    }
    // The room's code in the corner, over everything, the covered edges too: drawn once with
    // the slide, so a video under it stays where it is shown (its own plane, or the texture
    // the slide is laid over).
    if let Some(crate::WaitingShown::Corner(waiting)) = layers.waiting {
        scene.append(&waiting.corner_scene(target_w, target_h), None);
    }
    overflow
}

/// The shapes, pictures and videos a slide's layout puts behind its words and in front of them,
/// as a slide (for what they show: the videos to play, the web pages and NDI sources to take);
/// any the slide has itself (as the slide the theme editor works on does) are left out, so
/// they are drawn once. `None` when there are none.
pub fn layout_objects(slide: &Slide, theme: &Theme) -> Option<Slide> {
    layout_slide(slide, theme, None)
}

/// Those of [`layout_objects`] drawn behind the slide's words, or (`in_front`) over them.
fn layout_layer(slide: &Slide, theme: &Theme, in_front: bool) -> Option<Slide> {
    layout_slide(slide, theme, Some(in_front))
}

fn layout_slide(slide: &Slide, theme: &Theme, in_front: Option<bool>) -> Option<Slide> {
    let template = theme.template_for(slide)?;
    // An object that follows something is drawn as this drawing has it (`Slide::layout_filled`):
    // its words filled in, or hidden by a live value, which is why hidden ones are left out after.
    let objects: Vec<Object> = template
        .objects
        .iter()
        .filter(|object| in_front.is_none_or(|front| template.in_front.contains(&object.id) == front))
        .filter(|object| !object.hidden && !slide.objects.iter().any(|own| own.id == object.id))
        .map(|object| slide.layout_filled.iter().find(|filled| filled.id == object.id).unwrap_or(object).clone())
        .filter(|object| !object.hidden)
        .collect();
    if objects.is_empty() {
        return None;
    }
    let mut behind = Slide::new(objects);
    behind.template = Some(template.id);
    Some(behind)
}

/// Draws only a slide's objects, with nothing behind them, to lay over another picture of the
/// same size (a screen's name while screens are identified, say).
pub fn build_overlay(fonts: &mut Fonts, slide: &Slide, theme: &Theme, target_w: u32, target_h: u32) -> Scene {
    let mut scene = Scene::new();
    let (x, y, w, _) = fit_rect(target_w, target_h);
    let to_target = Affine::translate((x, y)) * Affine::scale(w / f64::from(SLIDE_WIDTH));
    draw_objects(&mut scene, fonts, to_target, slide, theme, 0.0);
    scene
}

/// Draws one of a slide's objects alone, on clear, all there and with its frame at `place`: for a slide
/// that covers the target, a picture of the object to move over the rest. `None` when the slide has no
/// such object.
pub fn build_object(
    fonts: &mut Fonts,
    slide: &Slide,
    object: (Uuid, SlideRect),
    theme: &Theme,
    target_w: u32,
    target_h: u32,
) -> Option<Scene> {
    let (id, place) = object;
    let mut slide = slide.clone();
    for object in &mut slide.objects {
        object.hidden = object.id != id;
    }
    slide.objects.iter_mut().find(|object| object.id == id)?.frame = Some(place);
    Some(build_overlay(fonts, &slide, theme, target_w, target_h))
}

/// How far an object with its frame at `place` reaches: the upright rectangle its frame fills, turned as
/// it is, and what its outline and its shadow add on every side; `None` for that where it isn't known
/// (words can leave their box, and an outline of its own its frame).
pub fn object_reach(object: &Object, place: SlideRect) -> (SlideRect, Option<f32>) {
    let frame = Rect::new(
        f64::from(place.x),
        f64::from(place.y),
        f64::from(place.x) + f64::from(place.w),
        f64::from(place.y) + f64::from(place.h),
    );
    let turned = Affine::rotate_about(f64::from(object.rotation).to_radians(), frame.center());
    let turned = if object.rotation == 0.0 { frame } else { turned.transform_rect_bbox(frame) };
    let line = object.stroke.map_or(0.0, |line| line.width.max(0.0));
    let shadow = object.shadow.map_or(0.0, |look| look.offset.abs() + 2.0 * look.blur.max(0.0));
    let known = object.outline.is_none() && !matches!(object.kind, ObjectKind::Text { .. });
    let reach =
        SlideRect { x: turned.x0 as f32, y: turned.y0 as f32, w: turned.width() as f32, h: turned.height() as f32 };
    (reach, known.then_some(line + shadow))
}

/// Where a box's words came to lie when they were drawn, in slide units: the size they were
/// fitted to, the middle of their box across the slide, their first line's top and last line's
/// bottom, and how far left and right their lines reach.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Laid {
    pub size: f32,
    pub centre: f32,
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
}

/// The end of a song's mark as it is drawn: its letters' size, its top, and the place across
/// the slide it is centred on, in slide units; and how solid it is, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EndMark {
    pub size: f32,
    pub top: f32,
    pub centre: f32,
    pub opacity: f32,
}

/// How far under the lowest words the mark's top is when it goes under them, in lines of the
/// largest words; and the least it is, on a full slide where the mark is pressed against the
/// lowest it may go.
const END_MARK_GAP: f32 = 0.5;
const END_MARK_LEAST_GAP: f32 = 0.25;

/// The smallest the mark is drawn, as a share of the largest words' size, where the words
/// can't be made smaller for it: the smallest size a theme can choose for it. With less room
/// than that it is left out.
const END_MARK_LEAST: f32 = 0.4;

/// A box of a slide's words as it was laid out: the place of its object on the slide, where
/// its words lie, and how solid the box is.
type Words = (usize, Laid, f32);

/// The largest of a slide's words (the first of them), which the mark takes its look and size
/// from, and the lowest (the last of them), which it goes under: as the slide lists its boxes.
fn largest_and_lowest(words: &[Words]) -> Option<(Words, Words)> {
    let largest = words.iter().copied().reduce(|best, next| if next.1.size > best.1.size { next } else { best })?;
    let lowest = words.iter().copied().reduce(|best, next| if next.1.bottom >= best.1.bottom { next } else { best })?;
    Some((largest, lowest))
}

/// The room for the mark under the lowest words (`lowest`), down to `floor`, the least gap kept,
/// and the size the theme wants it at beside the largest words (`sized`). Whether it fits and
/// where it goes are both worked out from these, so they never disagree by a rounding: words
/// that made room for the mark always get it.
fn end_mark_room(sized: Laid, lowest: Laid, floor: f32, look: &sp_model::EndLook) -> (f32, f32) {
    (floor - (lowest.bottom + sized.size * END_MARK_LEAST_GAP), sized.size * f32::from(look.size) / 100.0)
}

/// Whether the mark has room on the slide at the size the theme gives it: under the lowest
/// words with the least gap, it ends no lower than `floor`.
fn end_mark_fits(words: &[(usize, Laid, f32)], floor: f32, look: &sp_model::EndLook) -> bool {
    largest_and_lowest(words).is_some_and(|((_, sized, _), (_, lowest, _))| {
        let (room, wanted) = end_mark_room(sized, lowest, floor, look);
        room >= wanted
    })
}

/// Where the end of a song's mark goes under a slide's words as they were laid out (`words`,
/// each with the place of its object on the slide and how solid that box is), with the look the
/// theme gives it (`look`): at its share of the size the largest words were fitted to (80% as
/// it comes), centred on the lowest words' box, and no more solid than either box. With it,
/// which words are the largest: the mark takes their look.
///
/// Under the last line, its top is half a line of the largest words under the lowest words'
/// last line, wherever that leaves it above `floor`, the lowest it may reach (the bottom of the
/// screen, or the copyright line's top): it may lie below the words' box. On a full slide it
/// moves up against `floor`, the gap closing to a quarter line at the least. For a look that
/// puts it at the bottom of the screen, it lies against `floor`.
///
/// With no room for it at its size even so (the words make room for it first, where their box
/// lets them: [`end_mark_shorter_box`]), it is drawn smaller, in the room there
/// is, down to 40% of the largest words' size. `None` when the slide has no words, or there
/// isn't that much room: it never lies over the words, and never past `floor`.
fn end_mark_place(words: &[(usize, Laid, f32)], floor: f32, look: &sp_model::EndLook) -> Option<(usize, EndMark)> {
    let ((largest, sized, sized_opacity), (_, lowest, lowest_opacity)) = largest_and_lowest(words)?;
    // The room under the words, the least gap kept, as `end_mark_fits` has it.
    let (room, wanted) = end_mark_room(sized, lowest, floor, look);
    let size = if room >= wanted {
        wanted
    } else if room >= sized.size * END_MARK_LEAST {
        room.min(wanted)
    } else {
        return None;
    };
    // The mark is one line as tall as its letters' size: this is the lowest its top may be.
    let lowest_top = floor - size;
    let mark = EndMark {
        size,
        top: match look.place {
            sp_model::EndPlace::Under => (lowest.bottom + sized.size * END_MARK_GAP).min(lowest_top),
            sp_model::EndPlace::Bottom => lowest_top,
        },
        centre: lowest.centre,
        opacity: sized_opacity.min(lowest_opacity).clamp(0.0, 1.0),
    };
    Some((largest, mark))
}

/// A slide's box of the song's own words: its look, and its place as the slide or the theme
/// gives it (a box that grows round its words is fitted to them when it is drawn: see
/// [`drawn_place`]). `None` for anything else, and for words turned or flipped (they lie
/// somewhere else than their layout says: the mark is never put under those).
fn song_words_box<'a>(
    template: &sp_model::ThemeTemplate,
    at: usize,
    object: &'a Object,
) -> Option<crate::fonts::WordsBox<'a>> {
    let ObjectKind::Text { text, style, spans, .. } = &object.kind else { return None };
    let own = object.paragraphs();
    let straight = object.rotation == 0.0 && !object.flip_h && !object.flip_v;
    if object.hidden || !straight || !object.holds_song_words() {
        return None;
    }
    let style = template.text_style(object.role.as_ref(), style)?;
    let rect = object.frame.unwrap_or_else(|| template.place_for(object.role.as_ref()));
    let main = object.role.as_ref() == Some(&sp_model::Role::primary());
    let paragraphs = object.shown_paragraphs.as_deref();
    Some(crate::fonts::WordsBox { at, main, text, spans, own, style, rect, paragraphs })
}

/// The place a box of words is drawn in: its own, or for a box set to fit its text, that place
/// grown or shrunk about its middle to the text's height.
fn drawn_place(fonts: &mut Fonts, words: &crate::fonts::WordsBox) -> SlideRect {
    if words.style.scaling == Scaling::ContainerUpOrDown {
        fitted_container(fonts, (words.text, words.spans, words.own), &words.style, words.rect)
    } else {
        words.rect
    }
}

/// How the end of a song's mark goes on a last slide: worked out once for a slide
/// ([`end_mark_plan`]) and remembered with the fonts, so a slide drawn again and again only
/// looks it up.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum MarkPlan {
    /// One mark, under the lowest of the song's words, as it always was: on a slide in one
    /// language, at the bottom of the screen, and where the theme asks for it under the last
    /// words only. With it, the box whose words are fitted to a shorter box than theirs to make
    /// room for it, and by how much ([`end_mark_shorter_box`]); `None` when none is.
    One(Option<(usize, f32)>),
    /// A mark under each language's words, on a slide with the main language's and the
    /// translation's, the lowest words' first.
    Each(Vec<LanguageMark>),
}

/// The mark under one language's words, on a slide in two languages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LanguageMark {
    /// Under the main language's words (`true`), or the translation's.
    pub main: bool,
    /// How far down the slide it may reach: the slide's own floor, or for words with the other
    /// language's under them, a quarter of a line of its words over the first line of those.
    /// `None` when it is left out because under its words it would lie over the other
    /// language's (words beside them that reach lower, or found where it would be drawn). With
    /// a floor, it is still left out where there is no room for it even at its smallest.
    pub floor: Option<f32>,
    /// The box of its words fitted to a shorter box than theirs, to make room for it, and by how
    /// much; `None` when none is.
    pub cut: Option<(usize, f32)>,
}

impl MarkPlan {
    /// How much shorter the box of the object at `at` is taken to be while its words are fitted
    /// and placed, if it makes room for a mark.
    fn cut_for(&self, at: usize) -> Option<f32> {
        let cut = |made_room: Option<(usize, f32)>| made_room.filter(|(box_at, _)| *box_at == at).map(|(_, by)| by);
        match self {
            MarkPlan::One(made_room) => cut(*made_room),
            MarkPlan::Each(languages) => languages.iter().find_map(|language| cut(language.cut)),
        }
    }
}

/// Whether a slide's object holds the main language's words (and not the translation's).
fn main_words(slide: &Slide, at: usize) -> bool {
    slide.objects.get(at).is_some_and(|object| object.role.as_ref() == Some(&sp_model::Role::primary()))
}

/// How the end of a song's mark goes on a last slide due one (`floor`: how far down it may
/// reach), with the look the theme gives it (`look`).
///
/// One mark, as it always was ([`MarkPlan::One`]), unless the slide has the song's words in two
/// languages and the theme puts the mark under the last line, under each language's words:
/// then a mark under each ([`MarkPlan::Each`], [`each_language_marks`]).
///
/// Worked out once for a slide: what it came to is remembered with the fonts
/// (`Fonts::mark_room`), by the words, their looks and places, `floor`, and the mark's look
/// (all of it but its colour, which moves nothing), so a slide drawn again and again (behind a
/// playing video, in the Program preview) only looks it up. Everything the plan comes to
/// follows from those, the floor of one language's mark over the other language's words among
/// it (where those words are drawn is their box, look and place, and their own mark's look and
/// floor). The words are laid out in the slide's own units, so one plan serves a screen of
/// any size.
fn end_mark_plan(
    fonts: &mut Fonts,
    slide: &Slide,
    template: &sp_model::ThemeTemplate,
    look: &sp_model::EndLook,
    floor: f32,
    time: f32,
) -> MarkPlan {
    let boxes: Vec<crate::fonts::WordsBox> = slide
        .objects
        .iter()
        .enumerate()
        .filter_map(|(at, object)| song_words_box(template, at, object))
        // Words that scroll lie nowhere for long: the mark is never put under them.
        .filter(|words| words.style.scroll == sp_model::Scroll::None)
        .collect();
    if boxes.is_empty() {
        return MarkPlan::One(None);
    }
    if let Some(known) = fonts.mark_room(&boxes, floor, look) {
        return known;
    }
    let plan = work_out_marks(fonts, slide, &boxes, look, floor, time);
    fonts.remember_mark_room(&boxes, floor, look, plan.clone());
    plan
}

/// A box of a slide's song words, measured: the box, the place its words are drawn in, and
/// whether they spill out of it.
type Measured<'a, 'b> = (&'b crate::fonts::WordsBox<'a>, SlideRect, bool);

/// What [`end_mark_plan`] remembers: the words measured as they will be drawn, with nothing
/// drawn, and where the marks go worked out.
fn work_out_marks(
    fonts: &mut Fonts,
    slide: &Slide,
    boxes: &[crate::fonts::WordsBox],
    look: &sp_model::EndLook,
    floor: f32,
    time: f32,
) -> MarkPlan {
    let mut places: Vec<Measured> = Vec::new();
    let mut words = Vec::new();
    for b in boxes {
        let rect = drawn_place(fonts, b);
        let (spilt, laid) = measure_text_box(fonts, (b.text, b.spans, b.own), &b.style, rect, time, b.paragraphs);
        let Some(laid) = laid else { continue };
        places.push((b, rect, spilt));
        words.push((b.at, laid, slide.objects.get(b.at).map_or(1.0, |object| object.opacity)));
    }
    let each = look.place == sp_model::EndPlace::Under && look.under == sp_model::EndUnder::EachLanguage;
    let languages = [true, false].map(|main| {
        let at: Vec<usize> = (0..words.len()).filter(|n| main_words(slide, words[*n].0) == main).collect();
        (main, at)
    });
    if !each || languages.iter().any(|(_, at)| at.is_empty()) {
        return MarkPlan::One(end_mark_shorter_box(fonts, &places, &words, look, floor, time));
    }
    each_language_marks(fonts, &places, &words, languages, look, floor, time)
}

/// How wide the end of a song's mark is drawn at `size` in the look of the words it follows.
fn end_mark_width(fonts: &mut Fonts, words: &BoxStyle, size: f32, mark: sp_model::EndMark) -> f32 {
    let style = end_mark_style(words, size, None);
    lay_out_within(fonts, &mark.text(), &[], &style, size, None).width()
}

/// A mark under each language's words ([`MarkPlan::Each`]), each placed, sized and fitted as the
/// one mark always is ([`end_mark_place`], [`end_mark_shorter_box`]), with its own words alone:
/// the lowest language's first, against the slide's floor, as one mark would be.
///
/// Words with the other language's under them (stacked, the one over the other) have their mark
/// between the two, over a floor a quarter of a line of their words above the other's first line
/// as it is drawn (after that language's words made room for their own mark): their words make
/// room for it as one mark's do, and never the other language's. Words beside the other
/// language's (side by side) each have their mark under them, against the slide's floor: the
/// other's are no floor to a mark that clears them across the slide. Words with the other
/// language's beside them and reaching lower, where the mark would lie, get none.
///
/// Last, each mark is checked where it will be drawn, at its size and width, against the box
/// round the other language's lines (from the first line's top to the last line's bottom, as
/// far across as the widest reaches): one that would lie in it is left out. A mark is never
/// drawn over words.
fn each_language_marks(
    fonts: &mut Fonts,
    places: &[Measured],
    words: &[Words],
    languages: [(bool, Vec<usize>); 2],
    look: &sp_model::EndLook,
    floor: f32,
    time: f32,
) -> MarkPlan {
    // The lowest words' language first.
    let lowest = |at: &[usize]| at.iter().map(|n| words[*n].1.bottom).fold(f32::MIN, f32::max);
    let mut languages = languages;
    languages.sort_by(|(_, a), (_, b)| lowest(b).total_cmp(&lowest(a)));
    // Each language's words as they will be drawn, and the look of its largest words.
    let mut drawn: Vec<(bool, Vec<Words>, BoxStyle)> = Vec::new();
    let mut plan = Vec::new();
    for (main, at) in &languages {
        let theirs: Vec<Words> = at.iter().map(|n| words[*n]).collect();
        let their_places: Vec<Measured> = at.iter().map(|n| places[*n]).collect();
        let Some(((largest, sized, _), (_, low, _))) = largest_and_lowest(&theirs) else { continue };
        let Some(style) = their_places.iter().find(|(b, _, _)| b.at == largest).map(|(b, _, _)| b.style.clone()) else {
            continue;
        };
        // Across the slide, the mark at its size reaches this far either side of its middle,
        // and a quarter of a line more, for outlines and shadows: the lines it may meet.
        let clear = sized.size * END_MARK_LEAST_GAP;
        let reach = end_mark_width(fonts, &style, sized.size * f32::from(look.size) / 100.0, look.mark) / 2.0 + clear;
        let mut own_floor = Some(floor);
        for (_, other, _) in drawn.iter().flat_map(|(_, words, _)| words) {
            let across = other.left < low.centre + reach && other.right > low.centre - reach;
            if !across || other.bottom <= low.bottom {
                continue;
            }
            own_floor =
                if other.top >= low.bottom { own_floor.map(|floor| floor.min(other.top - clear)) } else { None };
        }
        let cut = own_floor.and_then(|floor| end_mark_shorter_box(fonts, &their_places, &theirs, look, floor, time));
        // Its words as they will be drawn: in a shorter box where they make room.
        let mut theirs = theirs;
        if let Some((cut_at, by)) = cut
            && let Some(n) = theirs.iter().position(|(at, _, _)| *at == cut_at)
            && let Some((b, rect, _)) = their_places.iter().find(|(b, _, _)| b.at == cut_at)
        {
            let shorter = SlideRect { h: (rect.h - by).max(1.0), ..*rect };
            if let (_, Some(laid)) =
                measure_text_box(fonts, (b.text, b.spans, b.own), &b.style, shorter, time, b.paragraphs)
            {
                theirs[n].1 = laid;
            }
        }
        drawn.push((*main, theirs, style));
        plan.push(LanguageMark { main: *main, floor: own_floor, cut });
    }
    // Where each mark will be drawn, checked against the other language's lines.
    for (n, (_, theirs, style)) in drawn.iter().enumerate() {
        let Some(floor) = plan[n].floor else { continue };
        let Some((_, mark)) = end_mark_place(theirs, floor, look) else { continue };
        let Some(((_, sized, _), _)) = largest_and_lowest(theirs) else { continue };
        let reach = end_mark_width(fonts, style, mark.size, look.mark) / 2.0 + sized.size * END_MARK_LEAST_GAP;
        let over = drawn.iter().enumerate().filter(|(other, _)| *other != n).flat_map(|(_, (_, words, _))| words).any(
            |(_, other, _)| {
                other.left < mark.centre + reach
                    && other.right > mark.centre - reach
                    && other.top < mark.top + mark.size
                    && other.bottom > mark.top
            },
        );
        if over {
            plan[n].floor = None;
        }
    }
    MarkPlan::Each(plan)
}

/// On a last slide too full for the end of a song's mark at its size, even pressed against
/// `floor`: how much shorter, at its bottom, the lowest words' box is taken to be while its
/// words are fitted and placed, so that they leave the mark its room. With it, which object
/// that box is. In the shorter box the words are fitted as their box fits them: where the box
/// had room to spare they only move up in it, at their size; where it had none they come out a
/// little smaller, if the theme makes words smaller to fit (or bigger to fill). `words` are the
/// words the mark goes under, as they were measured, and `places` their boxes, in the same order.
///
/// `None` when there is room as it is, and when no shorter box gives it without the words
/// spilling out of their box: words that keep their size in a box they fill, words already at
/// their least size, a box that grows round its words. The mark is then drawn smaller
/// ([`end_mark_place`]).
///
/// The least cut that gives the mark its room is looked for. It is worked out once for a slide,
/// with the rest of its plan ([`end_mark_plan`]).
fn end_mark_shorter_box(
    fonts: &mut Fonts,
    places: &[Measured],
    words: &[Words],
    look: &sp_model::EndLook,
    floor: f32,
    time: f32,
) -> Option<(usize, f32)> {
    if end_mark_fits(words, floor, look) {
        return None;
    }
    let ((_, sized, _), (lowest, low, _)) = largest_and_lowest(words)?;
    let place = words.iter().position(|(at, _, _)| *at == lowest)?;
    let (b, rect, spilt) = places[place];
    // Words that spill out of their box already, or whose box is made to fit them, have
    // nothing to give.
    if spilt || b.style.scaling == Scaling::ContainerUpOrDown {
        return None;
    }
    // How far the mark, at its size and with the least gap, passes the floor as things are.
    let short_by = low.bottom + sized.size * END_MARK_LEAST_GAP + sized.size * f32::from(look.size) / 100.0 - floor;
    // The trials' sizes are not remembered: only the one the slide is then drawn at is.
    fonts.trying = true;
    // Whether the mark has its room with the box this much shorter, the words still inside it.
    let mut fits_with = |cut: f32| {
        let shorter = SlideRect { h: (rect.h - cut).max(1.0), ..rect };
        let (spilt, laid) = measure_text_box(fonts, (b.text, b.spans, b.own), &b.style, shorter, time, b.paragraphs);
        let Some(laid) = laid.filter(|_| !spilt) else { return false };
        let mut trial = words.to_vec();
        trial[place].1 = laid;
        end_mark_fits(&trial, floor, look)
    };
    // The cuts tried, least first. Words in the middle of a box with room to spare move up by
    // half of what the box loses, and words at its bottom by all of it, so the shortfall and
    // twice the shortfall come first; then a sixteenth of the box at a time, for words that
    // must come out smaller, which they do in steps. As the box gets shorter the words' last
    // line only ever moves up, until they would spill out of it: so the first cut that gives
    // the room is near the least that does, and halving between it and the one before finds
    // that. A small cut is never passed over for a large one.
    let mut cuts: Vec<f32> =
        [short_by, short_by * 2.0].into_iter().chain((1..=14).map(|n| rect.h * n as f32 / 16.0)).collect();
    cuts.retain(|cut| *cut > 0.0 && *cut < rect.h);
    cuts.sort_by(f32::total_cmp);
    let mut too_little = 0.0;
    let mut enough = None;
    for cut in cuts {
        if fits_with(cut) {
            enough = Some(cut);
            break;
        }
        too_little = cut;
    }
    if let Some(enough) = enough.as_mut() {
        for _ in 0..8 {
            let middle = (too_little + *enough) / 2.0;
            if fits_with(middle) {
                *enough = middle;
            } else {
                too_little = middle;
            }
        }
    }
    fonts.trying = false;
    enough.map(|cut| (b.at, cut))
}

/// Why a slide due the end of a song's mark was drawn without it (or without one of its two).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkLeftOut {
    /// There was no room for it under the words, even at its smallest.
    NoRoom,
    /// Under one language's words it would have lain over the other language's words beside
    /// them, so it was left out on purpose.
    OverTheOtherLanguage,
}

thread_local! {
    /// The slide last drawn on this thread that was due the end of a song's mark and got none
    /// (or not every one), and why, until it is asked for ([`take_end_mark_left_out`]) or the
    /// same slide is drawn with every mark.
    static END_MARK_LEFT_OUT: std::cell::Cell<Option<(sp_model::Uuid, MarkLeftOut)>> =
        const { std::cell::Cell::new(None) };
}

/// The slide (by its id) that was drawn on this thread since the last call due the end of a
/// song's mark and without it (or one of its two), and why: for the app to say so in its log,
/// once, of that slide, whichever drawing found it (a screen's, the Program preview's, an NDI
/// picture's).
pub fn take_end_mark_left_out() -> Option<(sp_model::Uuid, MarkLeftOut)> {
    END_MARK_LEFT_OUT.with(|left_out| left_out.replace(None))
}

/// What drawing a slide's objects came to: whether any text overflowed its box; where the
/// song's words lie, box by box (with the place of its object on the slide and how solid the
/// box is), which is looked at only for a slide that asks for the end of a song's mark (and in
/// the tests); the mark under the lowest words, if it was drawn; and every mark drawn, the
/// lowest words' first, each with the object whose words' look it took (the largest words it
/// is under).
pub(crate) struct Painted {
    pub overflow: bool,
    #[cfg_attr(not(test), expect(dead_code, reason = "the tests compare the words with the mark on and off"))]
    pub words: Vec<(usize, Laid, f32)>,
    #[cfg_attr(not(test), expect(dead_code, reason = "the tests look at where the mark went"))]
    pub end_mark: Option<EndMark>,
    #[cfg_attr(not(test), expect(dead_code, reason = "the tests look at where each mark went"))]
    pub end_marks: Vec<(usize, EndMark)>,
}

/// Draws a slide's objects, and under its words the end of a song's mark when the slide asks
/// for it ([`Slide::end_mark`]).
fn draw_objects(
    scene: &mut Scene,
    fonts: &mut Fonts,
    to_target: Affine,
    slide: &Slide,
    theme: &Theme,
    time: f32,
) -> Painted {
    let mut overflow = false;
    // The slide is drawn with one of the theme's templates: the one it names, or the one
    // that suits what is on it.
    let template = theme.template_for(slide);
    // Without the words the template has no box for, on every screen: they would otherwise be
    // drawn in another's box, over its words (`ThemeTemplate::shown`). Everything below sees
    // the slide as it is shown.
    let shown = template.map(|template| template.shown(slide));
    let slide: &Slide = shown.as_deref().unwrap_or(slide);
    // Where the words lie is kept only for a slide that gets the mark.
    let marking = (slide.end_mark.is_some() && !slide.words_hidden) || cfg!(test);
    let mut words = Vec::new();
    // Where the marks go. A last slide too full for one: the words it goes under are fitted to
    // a shorter box, so they move up in theirs, or come out a little smaller, and leave it room.
    let plan = match (slide.end_mark, template) {
        (Some(floor), Some(template)) if !slide.words_hidden => {
            Some(end_mark_plan(fonts, slide, template, &theme.end_look, floor, time))
        }
        _ => None,
    };
    for (at, object) in slide.objects.iter().enumerate().filter(|(_, object)| !object.hidden) {
        let Some(template) = template else { continue };
        let rect = object.frame.unwrap_or_else(|| template.place_for(object.role.as_ref()));
        // A text box set to fit its text grows or shrinks about its middle to the text's height.
        let text_look = object.text_style().and_then(|style| {
            if object.is_linked_text() {
                template.object_text_base(object).map(|base| style.over(&base))
            } else {
                template.text_style(object.role.as_ref(), style)
            }
        });
        let rect = match (&object.kind, &text_look) {
            (ObjectKind::Text { text, spans, .. }, Some(look))
                if look.scaling == Scaling::ContainerUpOrDown
                    && bent::wanted(object.words_along.as_ref(), text, look).is_none() =>
            {
                fitted_container(fonts, (text, spans, object.paragraphs()), look, rect)
            }
            _ => rect,
        };
        // Turn the object about its own centre.
        let centre = (f64::from(rect.x + rect.w / 2.0), f64::from(rect.y + rect.h / 2.0));
        let mirror = Affine::translate(centre)
            * Affine::scale_non_uniform(if object.flip_h { -1.0 } else { 1.0 }, if object.flip_v { -1.0 } else { 1.0 })
            * Affine::translate((-centre.0, -centre.1));
        let turned = Affine::rotate_about(f64::from(object.rotation).to_radians(), centre) * mirror;
        let placed = to_target * turned;
        let within = object.shown_within();
        if let Some(SlideRect { x, y, w, h }) = within {
            let [x, y, w, h] = [x, y, w, h].map(f64::from);
            scene.push_clip_layer(Fill::NonZero, to_target, &Rect::new(x, y, x + w, y + h));
        }
        let faded = object.opacity < 1.0;
        if faded {
            let whole_slide = Rect::new(0.0, 0.0, f64::from(SLIDE_WIDTH), f64::from(SLIDE_HEIGHT));
            scene.push_layer(Fill::NonZero, Mix::Normal, object.opacity.clamp(0.0, 1.0), to_target, &whole_slide);
        }
        // The object's outline: its shape, or the box a text object sits in.
        let (x, y, w, h) = (f64::from(rect.x), f64::from(rect.y), f64::from(rect.w), f64::from(rect.h));
        // A shape's own outline is drawn in place of its form, path by path. A picture's is what it
        // is cut to, if anything is filled in it.
        let own = object.outline.as_ref().filter(|own| match object.kind {
            ObjectKind::Shape { .. } => true,
            ObjectKind::Image { .. } => own.paths().iter().any(|path| path.fill != PathFill::None),
            _ => false,
        });
        // A picture cut to a circle has the circle's square as its outline's bounds, so its
        // shadow, fill and outline go round with it.
        let (bounds, radius) = match &object.kind {
            ObjectKind::Shape { shape: Shape::Rectangle, .. } => (Rect::new(x, y, x + w, y + h), Some(0.0)),
            ObjectKind::Shape { shape: Shape::RoundedRect, corner } => {
                (Rect::new(x, y, x + w, y + h), Some(rounded_radius(w, h, *corner)))
            }
            ObjectKind::Shape { .. } => (Rect::new(x, y, x + w, y + h), None),
            ObjectKind::Screen { corner, .. } => {
                (Rect::new(x, y, x + w, y + h), Some(f64::from(corner.max(0.0)).min(w.min(h) / 2.0)))
            }
            ObjectKind::Image { mask, corner, .. } => {
                let mask = if own.is_some() { ImageMask::None } else { *mask };
                let (bounds, radius) = picture_outline(mask, *corner, rect);
                (bounds, Some(radius))
            }
            _ => (Rect::new(x, y, x + w, y + h), Some(0.0)),
        };
        let outline = match &object.kind {
            ObjectKind::Shape { shape, corner } => shape_path(*shape, *corner, rect),
            _ => box_path(bounds, radius.unwrap_or_default()),
        };
        if let Some(own) = own {
            draw_own_outline(scene, placed, object, own, bounds);
        } else if let Some(look) = object.shadow {
            let alpha = shadow_alpha(look);
            if alpha > 0.0 {
                let shadowed = placed * shadow_offset(look);
                let std_dev = f64::from(look.blur.max(0.0)) / 2.0;
                let ink = color(Rgba { a: 255, ..look.color });
                match (std_dev, radius) {
                    (0.0, _) => scene.fill(Fill::NonZero, shadowed, ink.multiply_alpha(alpha), None, &outline),
                    (_, Some(radius)) => {
                        scene.draw_blurred_rounded_rect(shadowed, bounds, ink.multiply_alpha(alpha), radius, std_dev);
                    }
                    _ => {
                        // Limit repeated path tessellation to one fill and at most 23 strokes.
                        let count = shadow_layer_count(alpha, 24);
                        let reach = 2.5 * std_dev;
                        // Apply opacity to the silhouette and its halo together. The strokes
                        // inside the outline then leave the filled silhouette at the chosen alpha.
                        scene.push_layer(Fill::NonZero, Mix::Normal, alpha, shadowed, &bounds.inflate(reach, reach));
                        for (width, layer_alpha) in shadow_layers(std_dev, alpha, alpha, count).take(count - 1) {
                            let stroke = Stroke::new(width).with_join(Join::Round);
                            scene.stroke(&stroke, shadowed, ink.multiply_alpha(layer_alpha), None, &outline);
                        }
                        scene.fill(Fill::NonZero, shadowed, ink, None, &outline);
                        scene.pop_layer();
                    }
                }
            }
        }
        // A box's own fill and gradient replace the template's together.
        let (fill, gradient) = match (&text_look, object.fill) {
            (Some(look), None) => (look.background, look.background_gradient.as_ref()),
            _ => (object.fill, object.gradient.as_ref()),
        };
        if let Some(fill) = fill.filter(|_| own.is_none()) {
            match gradient.filter(|gradient| gradient.on()) {
                Some(gradient) => {
                    gradients::fill(scene, Fill::NonZero, placed, (gradient, fill), bounds, &outline);
                }
                None => scene.fill(Fill::NonZero, placed, color(fill), None, &outline),
            }
        }
        if let Some(line) = object.stroke.filter(|line| line.width > 0.0 && own.is_none()) {
            match object.line_look.as_deref() {
                None => scene.stroke(&Stroke::new(f64::from(line.width)), placed, color(line.color), None, &outline),
                Some(look) => {
                    let pattern = dashes_of(scene, look, line.width, longest(&outline.to_path(0.1)));
                    let stroke = lined_stroke(look, &pattern, f64::from(line.width));
                    scene.stroke(&stroke, placed, &line_brush(line, Some(look), bounds), None, &outline);
                }
            }
        }
        if let ObjectKind::Image { file, fit, .. } = &object.kind {
            if let Some(own) = own {
                scene.push_clip_layer(Fill::EvenOdd, placed, &filled_path(own, bounds));
            }
            draw_picture(scene, placed, file, *fit, rect, &outline);
            if own.is_some() {
                scene.pop_layer();
            }
        }
        if let ObjectKind::Web { .. } = &object.kind {
            draw_web(scene, placed, object_web_url(object), rect, &outline);
        }
        if let ObjectKind::Ndi { source, scaling, .. } = &object.kind {
            draw_ndi(scene, fonts, placed, source, *scaling, template, rect, &outline);
        }
        if let ObjectKind::Mirror { scaling, .. } = &object.kind {
            draw_mirror(scene, fonts, placed, *scaling, template, rect, &outline);
        }
        if let ObjectKind::Screen { screen, label, .. } = &object.kind {
            draw_screen(scene, placed, *screen, rect, &outline);
            if !label.trim().is_empty() {
                draw_screen_label(scene, fonts, placed, label, template, rect, &outline);
            }
        }
        // While the slide's words are hidden, the box (its place, worked out from its words when
        // it is fitted to them, and its own fill, outline and shadow) is drawn as ever, and its
        // words are not: their fill, outline and shadow, and the bands behind their lines.
        if let ObjectKind::Text { text, spans, .. } = &object.kind
            && let Some(style) = text_look
            && !slide.words_hidden
        {
            // The words that make room for the mark are fitted to a shorter box than theirs
            // (the box itself, drawn above, is as ever).
            let words_rect = match plan.as_ref().and_then(|plan| plan.cut_for(at)) {
                Some(cut) => SlideRect { h: (rect.h - cut).max(1.0), ..rect },
                None => rect,
            };
            let shown = (text.as_str(), spans.as_slice(), object.paragraphs());
            let paragraphs = object.shown_paragraphs.as_deref();
            // Words bent along lines fill their box by themselves: never too large for it, and no place
            // for a mark under them.
            let bent = bent::wanted(object.words_along.as_ref(), text, &style)
                .and_then(|along| bent::bent(fonts, shown, &style, (rect.w, rect.h), along));
            let draw = |scene: &mut Scene, fonts: &mut Fonts, placed, paragraphs: Option<&[f32]>| match &bent {
                Some(bent) => {
                    bent::draw(scene, placed, bent, shown, &style, rect, paragraphs);
                    (false, None)
                }
                None => draw_text_box(scene, fonts, placed, shown, &style, words_rect, time, paragraphs),
            };
            let (spilt, laid) = draw(scene, fonts, placed, paragraphs);
            for moving in &object.moving_paragraphs {
                // Drawn as it will lie, with none of the others, and that moved and faded.
                let mut only = vec![0.0; moving.paragraph + 2];
                only[moving.paragraph] = 1.0;
                let lies = match &bent {
                    Some(_) => None,
                    None => measure_text_box(fonts, shown, &style, words_rect, time, Some(&only)).1,
                };
                let (left, top, right, bottom) = lies
                    .map_or((rect.x, rect.y, rect.x + rect.w, rect.y + rect.h), |laid| {
                        (laid.left, laid.top, laid.right, laid.bottom)
                    });
                // (It moves over the slide: in a box that is turned, from where it lies there.)
                let lies = Rect::new(f64::from(left), f64::from(top), f64::from(right), f64::from(bottom));
                let lies = turned.transform_rect_bbox(lies);
                let lies =
                    SlideRect { x: lies.x0 as f32, y: lies.y0 as f32, w: lies.width() as f32, h: lies.height() as f32 };
                let edge = within.unwrap_or(sp_model::WHOLE_SLIDE);
                let (at, shows) = sp_model::on_its_way(moving.effect, moving.direction, moving.amount, lies, edge);
                let scale = if lies.w > 0.0 { f64::from(at.w / lies.w) } else { 1.0 };
                let moved = Affine::translate((f64::from(at.x), f64::from(at.y)))
                    * Affine::scale(scale)
                    * Affine::translate((-f64::from(lies.x), -f64::from(lies.y)));
                let whole_slide = Rect::new(0.0, 0.0, f64::from(SLIDE_WIDTH), f64::from(SLIDE_HEIGHT));
                scene.push_layer(Fill::NonZero, Mix::Normal, shows, to_target, &whole_slide);
                draw(scene, fonts, to_target * moved * turned, Some(&only));
                scene.pop_layer();
            }
            overflow |= spilt;
            // The mark goes under the song's own words (the main language's and the
            // translation's), never under a caption, a clock or a deck's text box. Words in a
            // box that is turned or flipped lie somewhere else on the slide than their layout
            // says: the mark is never put under those either.
            let straight = object.rotation == 0.0 && !object.flip_h && !object.flip_v;
            if marking && straight && object.holds_song_words() {
                words.extend(laid.map(|laid| (at, laid, object.opacity)));
            }
        }
        if faded {
            scene.pop_layer();
        }
        if within.is_some() {
            scene.pop_layer();
        }
    }
    // The end of a song's mark, on a layer of its own over the slide's objects: the words above
    // were laid out and drawn without it. Each mark takes the look of the largest words it is
    // under.
    let mut end_mark = None;
    let mut end_marks = Vec::new();
    // Whether a mark was due under words that were drawn and left out, and why (the first found).
    let mut left_out = None;
    let mut draw_mark = |scene: &mut Scene, fonts: &mut Fonts, largest: usize, mark: EndMark| -> bool {
        let Some(template) = template else { return false };
        let Some(object) = slide.objects.get(largest) else { return false };
        let ObjectKind::Text { style, .. } = &object.kind else { return false };
        let Some(look) = template.text_style(object.role.as_ref(), style) else { return false };
        draw_end_mark(scene, fonts, to_target, &look, mark, &theme.end_look);
        end_marks.push((largest, mark));
        true
    };
    match (slide.end_mark, &plan) {
        (Some(floor), Some(MarkPlan::One(_))) => {
            if let Some((largest, mark)) = end_mark_place(&words, floor, &theme.end_look)
                && draw_mark(scene, fonts, largest, mark)
            {
                end_mark = Some(mark);
            }
            if !words.is_empty() && end_mark.is_none() {
                left_out = Some(MarkLeftOut::NoRoom);
            }
        }
        (Some(_), Some(MarkPlan::Each(languages))) => {
            for (n, language) in languages.iter().enumerate() {
                let theirs: Vec<Words> =
                    words.iter().copied().filter(|(at, _, _)| main_words(slide, *at) == language.main).collect();
                if theirs.is_empty() {
                    continue;
                }
                let Some(floor) = language.floor else {
                    left_out.get_or_insert(MarkLeftOut::OverTheOtherLanguage);
                    continue;
                };
                match end_mark_place(&theirs, floor, &theme.end_look) {
                    Some((largest, mark)) if draw_mark(scene, fonts, largest, mark) => {
                        if n == 0 {
                            end_mark = Some(mark);
                        }
                    }
                    _ => {
                        left_out.get_or_insert(MarkLeftOut::NoRoom);
                    }
                }
            }
        }
        _ => {}
    }
    // Due, with words to go under, and left out: the app's log says so, and why, of this slide.
    // Drawn with every mark after all (another theme's screen, another floor), it has nothing
    // to say.
    if slide.end_mark.is_some() && !slide.words_hidden && !words.is_empty() {
        END_MARK_LEFT_OUT.with(|noted| {
            if let Some(why) = left_out {
                noted.set(Some((slide.id, why)));
            } else if noted.get().is_some_and(|(id, _)| id == slide.id) {
                noted.set(None);
            }
        });
    }
    Painted { overflow, words, end_mark, end_marks }
}

/// A shape's own outline, path by path from the bottom, each with its fill and then its line, over
/// the shadow of them all. `bounds` is the object's box, which a gradient runs across whole.
fn draw_own_outline(scene: &mut Scene, placed: Affine, object: &Object, outline: &sp_model::Outline, bounds: Rect) {
    let line = object.stroke.filter(|line| line.width > 0.0);
    let line_width = |path: &OutlinePath| line.filter(|_| path.line).map(|line| f64::from(line.width));
    let filled = |path: &OutlinePath| object.fill.is_some() && path.fill != PathFill::None;
    // (A picture fills its outline too, and so casts the shadow of all of it.)
    let picture = matches!(object.kind, ObjectKind::Image { .. });
    let casts = |path: &OutlinePath| filled(path) || (picture && path.fill != PathFill::None);
    let shadow = object.shadow.filter(|look| shadow_alpha(*look) > 0.0);
    let drawn: Vec<_> = outline.paths().iter().map(|path| (path, own_path(&path.steps, bounds))).collect();
    // Its dashes, or an unbroken line when they would take the scene past its most.
    let along: f64 = drawn.iter().filter(|(path, _)| path.line).map(|(_, drawn)| longest(drawn)).sum();
    let times = if shadow.is_some() { 2.0 } else { 1.0 };
    let pattern = line
        .zip(outline.look())
        .map_or_else(Vec::new, |(line, look)| dashes_of(scene, look, line.width, along * times));
    let mut ends_left = MOST_LINE_ENDS;
    // Each path with what is filled of it, the line along it and that line's ends.
    let paths: Vec<_> = drawn
        .into_iter()
        .map(|(path, drawn)| {
            let lined = match (line_width(path), outline.look()) {
                (Some(width), Some(look)) => Lined::new(&drawn, look, &pattern, width, &mut ends_left),
                (width, _) => Lined { along: None, stroke: plain_line(width.unwrap_or(0.0)), ends: BezPath::new() },
            };
            (path, drawn, lined)
        })
        .collect();
    let draw_line = |scene: &mut Scene, placed: Affine, ink: &Brush, drawn: &BezPath, lined: &Lined| {
        scene.stroke(&lined.stroke, placed, ink, None, lined.along.as_ref().unwrap_or(drawn));
        if !lined.ends.elements().is_empty() {
            scene.fill(Fill::NonZero, placed, ink, None, &lined.ends);
        }
    };
    if let Some(look) = shadow {
        let alpha = shadow_alpha(look);
        let shadowed = placed * shadow_offset(look);
        let std_dev = f64::from(look.blur.max(0.0)) / 2.0;
        let ink = color(Rgba { a: 255, ..look.color });
        // As a form's shadow (see `draw_objects`), with fewer passes for an outline of many
        // steps: each pass draws all of them again.
        let steps: usize = outline.paths().iter().map(|path| path.steps.len()).sum();
        let most = (MOST_SHADOW_STEPS / steps.max(1)).clamp(1, 24);
        let count = if std_dev > 0.0 { shadow_layer_count(alpha, most) } else { 1 };
        let whole = paths
            .iter()
            .map(|(_, path, lined)| path.control_box().union(lined.reach(path)))
            .reduce(|a, b| a.union(b))
            .unwrap_or(bounds);
        let reach = 2.5 * std_dev + line.map_or(0.0, |line| f64::from(line.width));
        scene.push_layer(Fill::NonZero, Mix::Normal, alpha, shadowed, &whole.inflate(reach, reach));
        for (width, layer_alpha) in shadow_layers(std_dev, alpha, alpha, count).take(count - 1) {
            for (path, drawn, _) in &paths {
                let round = Stroke::new(width + line_width(path).unwrap_or(0.0)).with_join(Join::Round);
                if casts(path) || line_width(path).is_some() {
                    scene.stroke(&round, shadowed, ink.multiply_alpha(layer_alpha), None, drawn);
                }
            }
        }
        for (path, drawn, lined) in &paths {
            if casts(path) {
                scene.fill(Fill::EvenOdd, shadowed, ink, None, drawn);
            }
            if line_width(path).is_some() {
                draw_line(scene, shadowed, &ink.into(), drawn, lined);
            }
        }
        scene.pop_layer();
    }
    for (path, drawn, lined) in &paths {
        if let Some(fill) = object.fill.filter(|_| filled(path)) {
            let fill = shaded(fill, path.fill);
            match object.gradient.as_ref().filter(|gradient| gradient.on()) {
                Some(gradient) => {
                    let gradient = gradient.coloured(|colour| shaded(colour, path.fill));
                    gradients::fill(scene, Fill::EvenOdd, placed, (&gradient, fill), bounds, drawn);
                }
                None => scene.fill(Fill::EvenOdd, placed, color(fill), None, drawn),
            }
        }
        if let Some(line) = line.filter(|_| path.line) {
            draw_line(scene, placed, &line_brush(line, outline.look(), bounds), drawn, lined);
        }
    }
}

/// What an outline fills, as the one path a picture is cut to. (Where two of its paths lie over
/// each other is a hole.)
fn filled_path(outline: &sp_model::Outline, bounds: Rect) -> BezPath {
    let filled = outline.paths().iter().filter(|path| path.fill != PathFill::None);
    filled.flat_map(|path| own_path(&path.steps, bounds)).collect()
}

/// An open line ends where it ends, not half its width further on.
fn plain_line(width: f64) -> Stroke {
    Stroke::new(width).with_caps(Cap::Butt)
}

/// A line as its look has it, but for its ends: `pattern` is its dashes in slide units.
fn lined_stroke(look: &sp_model::LineLook, pattern: &[f64], width: f64) -> Stroke {
    use sp_model::{LineCap, LineJoin};
    let cap = match look.cap {
        LineCap::Flat => Cap::Butt,
        LineCap::Round => Cap::Round,
        LineCap::Square => Cap::Square,
    };
    let join = match look.join {
        LineJoin::Round => Join::Round,
        LineJoin::Miter => Join::Miter,
        LineJoin::Bevel => Join::Bevel,
    };
    // (How far a sharp corner reaches: as the files we take them from have it.)
    let stroke = Stroke::new(width).with_caps(cap).with_join(join).with_miter_limit(8.0);
    if pattern.is_empty() { stroke } else { stroke.with_dashes(0.0, pattern.iter().copied()) }
}

/// The dashes of lines so long in all, or none (an unbroken line) when they would take the scene
/// past its most.
fn dashes_of(scene: &Scene, look: &sp_model::LineLook, width: f32, along: f64) -> Vec<f64> {
    let pattern: Vec<f64> = look.dashes.iter().map(|length| f64::from(*length) * f64::from(width)).collect();
    let dashes = along / pattern.iter().sum::<f64>() * pattern.len() as f64;
    let few = dashes + f64::from(scene.encoding().n_path_segments) <= MOST_WITH_DASHES;
    if few { pattern } else { Vec::new() }
}

/// What a line is drawn with: its colour, or a gradient over the object's box.
fn line_brush(line: sp_model::StrokeLook, look: Option<&sp_model::LineLook>, bounds: Rect) -> Brush {
    match look.and_then(|look| look.gradient.as_ref()) {
        Some(gradient) => gradients::brush(gradient, line.color, bounds),
        None => color(line.color).into(),
    }
}

/// A path's line as its look has it.
struct Lined {
    /// The line itself, shorter where an end takes its place; `None` where it is the whole path.
    along: Option<BezPath>,
    stroke: Stroke,
    ends: BezPath,
}

/// The most a scene holds, in lines and curves, for one more outline to be dashed in it. Past it
/// lines are drawn unbroken: each dash is worked out again every time the scene is built, so a
/// small file could otherwise ask for millions.
const MOST_WITH_DASHES: f64 = 20_000.0;

/// The most ends one outline's lines have; the rest end plain.
const MOST_LINE_ENDS: usize = 100;

/// How long a path is at the most: from control point to control point.
fn longest(drawn: &BezPath) -> f64 {
    let length = |piece: PathSeg| match piece {
        PathSeg::Line(line) => (line.p1 - line.p0).hypot(),
        PathSeg::Quad(quad) => (quad.p1 - quad.p0).hypot() + (quad.p2 - quad.p1).hypot(),
        PathSeg::Cubic(c) => (c.p1 - c.p0).hypot() + (c.p2 - c.p1).hypot() + (c.p3 - c.p2).hypot(),
    };
    drawn.segments().map(length).sum()
}

impl Lined {
    fn new(drawn: &BezPath, look: &sp_model::LineLook, pattern: &[f64], width: f64, ends_left: &mut usize) -> Lined {
        let stroke = lined_stroke(look, pattern, width);
        if look.start.is_none() && look.end.is_none() {
            return Lined { along: None, stroke, ends: BezPath::new() };
        }
        let (mut along, mut ends) = (BezPath::new(), BezPath::new());
        let mut take = |end: Option<sp_model::LineEnd>| {
            let end = end.filter(|_| *ends_left > 0);
            *ends_left -= usize::from(end.is_some());
            end
        };
        for piece in drawn.elements().chunk_by(|_, next| !matches!(next, PathEl::MoveTo(_))) {
            let mut pieces: Vec<PathSeg> = vello::kurbo::segments(piece.iter().copied()).collect();
            // (A piece that lies on one point has no direction.)
            pieces.retain(|piece| piece.start() != piece.end() || matches!(piece, PathSeg::Cubic(_)));
            if !matches!(piece.last(), Some(PathEl::ClosePath)) {
                if let (Some(end), Some(last)) = (take(look.end), pieces.last_mut()) {
                    *last = line_end(&mut ends, end, width, *last);
                }
                if let (Some(start), Some(first)) = (take(look.start), pieces.first_mut()) {
                    *first = line_end(&mut ends, start, width, first.reverse()).reverse();
                }
                along.extend(BezPath::from_path_segments(pieces.into_iter()).elements().iter().copied());
            } else {
                along.extend(piece.iter().copied());
            }
        }
        Lined { along: Some(along), stroke, ends }
    }

    /// The box round what is drawn.
    fn reach(&self, drawn: &BezPath) -> Rect {
        if self.ends.elements().is_empty() { drawn.control_box() } else { self.ends.control_box() }
    }
}

/// Puts `end` where `piece` ends, pointing on as the line does there. What is left of the piece.
fn line_end(ends: &mut BezPath, end: sp_model::LineEnd, width: f64, piece: PathSeg) -> PathSeg {
    use sp_model::LineEndForm::{Barbed, Diamond, Open, Round, Triangle};
    let (long, half) = (f64::from(end.length) * width, f64::from(end.width) * width / 2.0);
    let tip = piece.end();
    // Where the line is as far from its end as the arrowhead is long, or where the piece begins.
    let whole = piece.arclen(0.1);
    let from = if whole > long { piece.inv_arclen(whole - long, 0.1).clamp(0.0, 1.0) } else { 0.0 };
    let way = tip - piece.eval(from);
    if way.hypot() < 1e-9 || long <= 0.0 || half <= 0.0 {
        return piece;
    }
    let way = way.normalize();
    let side = Vec2::new(-way.y, way.x);
    // A point so far back from the tip and so far to the side.
    let at = |back: f64, out: f64| tip - way * back + side * out;
    let mut form = |points: &[vello::kurbo::Point]| {
        ends.move_to(points[0]);
        points[1..].iter().for_each(|point| ends.line_to(*point));
        ends.close_path();
    };
    // How much of the line gives way, so that its square end doesn't show past the tip.
    let gives_way = match end.form {
        Triangle => {
            form(&[at(0.0, 0.0), at(long, half), at(long, -half)]);
            long * 0.9
        }
        Barbed => {
            form(&[at(0.0, 0.0), at(long, half), at(long * 0.6, 0.0), at(long, -half)]);
            long * 0.55
        }
        Open => {
            // Two strokes as wide as the line, from the tip back.
            let slant = Vec2::new(long, half).normalize();
            let (back, out) = (slant.y * width, slant.x * width);
            let inner = back + out * long / half;
            form(&[
                at(0.0, 0.0),
                at(long, half),
                at(long + back, half - out),
                at(inner, 0.0),
                at(long + back, out - half),
                at(long, -half),
            ]);
            inner * 0.9
        }
        Diamond => {
            form(&[at(-long / 2.0, 0.0), at(0.0, half), at(long / 2.0, 0.0), at(0.0, -half)]);
            0.0
        }
        Round => {
            let oval = Ellipse::new(tip, (long / 2.0, half), way.atan2());
            ends.extend(oval.to_path(0.1).elements().iter().copied());
            0.0
        }
    };
    if gives_way <= 0.0 {
        return piece;
    }
    let to = if whole > gives_way { piece.inv_arclen(whole - gives_way, 0.1).clamp(0.0, 1.0) } else { 0.0 };
    piece.subsegment(0.0..to)
}

/// The most steps a shadow of an outline draws, all its passes together.
const MOST_SHADOW_STEPS: usize = 24_000;

/// The steps of an outline's path, in slide units: its points are shares of `bounds`.
fn own_path(steps: &[OutlineStep], bounds: Rect) -> BezPath {
    let at = |[x, y]: [f32; 2]| (bounds.x0 + f64::from(x) * bounds.width(), bounds.y0 + f64::from(y) * bounds.height());
    let mut path = BezPath::with_capacity(steps.len());
    for step in steps {
        match *step {
            OutlineStep::Move(to) => path.move_to(at(to)),
            OutlineStep::Line(to) => path.line_to(at(to)),
            OutlineStep::Curve(a, b, to) => path.curve_to(at(a), at(b), at(to)),
            OutlineStep::Close => path.close_path(),
        }
    }
    path
}

/// A fill as a path of an outline has it: mixed with white or black.
fn shaded(fill: Rgba, how: PathFill) -> Rgba {
    let (with, share) = match how {
        PathFill::None | PathFill::Own => return fill,
        PathFill::Lighter => (255.0, 0.4),
        PathFill::SlightlyLighter => (255.0, 0.2),
        PathFill::Darker => (0.0, 0.4),
        PathFill::SlightlyDarker => (0.0, 0.2),
    };
    let mixed = |c: u8| (f32::from(c) + (with - f32::from(c)) * share).round() as u8;
    Rgba { r: mixed(fill.r), g: mixed(fill.g), b: mixed(fill.b), a: fill.a }
}

/// The look the end of a song's mark is drawn in: the face, weight, outline and shadow of the
/// words it follows (`words`), in their colour unless the theme chose one for it (`colour`), at
/// `size`, on one line of its own that nothing else of their look changes.
fn end_mark_style(words: &BoxStyle, size: f32, colour: Option<Rgba>) -> BoxStyle {
    let plain = plain_look(words.clone());
    BoxStyle {
        size,
        min_size: size,
        align: Align::Center,
        valign: VAlign::Top,
        scaling: Scaling::None,
        line_height: 1.0,
        fill: colour.unwrap_or(plain.fill),
        ..plain
    }
}

/// Draws the end of a song's mark as the theme has it (`end`: which mark, and its colour if it
/// has one of its own), in the look of the words it follows (`look`).
fn draw_end_mark(
    scene: &mut Scene,
    fonts: &mut Fonts,
    to_target: Affine,
    look: &BoxStyle,
    mark: EndMark,
    end: &sp_model::EndLook,
) {
    let style = end_mark_style(look, mark.size, end.colour);
    // Room for the three marks whatever the face: they are centred in it and never wrap.
    let room = mark.size * 20.0;
    let rect = SlideRect { x: mark.centre - room / 2.0, y: mark.top, w: room, h: mark.size };
    // As solid as the words it follows, no more.
    let faded = mark.opacity < 1.0;
    if faded {
        let whole_slide = Rect::new(0.0, 0.0, f64::from(SLIDE_WIDTH), f64::from(SLIDE_HEIGHT));
        scene.push_layer(Fill::NonZero, Mix::Normal, mark.opacity, to_target, &whole_slide);
    }
    draw_text_box(scene, fonts, to_target, (&end.mark.text(), &[], &[]), &style, rect, 0.0, None);
    if faded {
        scene.pop_layer();
    }
}

/// A box's look with everything that changes its words or moves them taken off: no capitals,
/// list marks, bands, scrolling, margins, spacing or baseline shift, and no underline. Its face,
/// weight, slant, colour, outline and shadow stay.
fn plain_look(look: BoxStyle) -> BoxStyle {
    BoxStyle {
        caps: sp_model::Caps::None,
        list: sp_model::ListStyle::None,
        line_transform: sp_model::LineTransform::None,
        line_fill: sp_model::LineFill { on: false, ..look.line_fill },
        scroll: sp_model::Scroll::None,
        underline: false,
        strike: false,
        letter_spacing: 0.0,
        paragraph_spacing: 0.0,
        baseline: 0.0,
        margins: [0.0; 4],
        ..look
    }
}

thread_local! {
    /// Whether a web page box with no picture yet is drawn as a placeholder, on this thread.
    static PLACEHOLDERS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether such placeholders are the Edit view's see-through ones (see
    /// [`shade_empty_boxes`]), on this thread.
    static SHADED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The screens' pictures a screen-picture object may show while a scene is built, on this
    /// thread (see [`with_screen_pictures`]).
    static SCREEN_PICTURES: std::cell::RefCell<Vec<ScreenPicture>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// What one screen shows, for a screen-picture object to show too: the very scene that screen
/// is drawn with, for a target of `width` by `height` pixels.
pub struct ScreenPicture {
    pub screen: sp_model::Uuid,
    pub scene: Scene,
    pub width: u32,
    pub height: u32,
}

/// Builds a scene (whatever `build` does) with these screens' pictures at hand: each
/// screen-picture object that names one of them shows its scene, scaled into its place. Any
/// other screen-picture object shows nothing (a stand-in in the operator's window). The
/// pictures are let go when `build` returns.
pub fn with_screen_pictures<R>(pictures: Vec<ScreenPicture>, build: impl FnOnce() -> R) -> R {
    let earlier = SCREEN_PICTURES.with(|kept| std::mem::replace(&mut *kept.borrow_mut(), pictures));
    let built = build();
    SCREEN_PICTURES.with(|kept| *kept.borrow_mut() = earlier);
    built
}

/// A screen-picture object: the screen's own scene, fitted into the object's place keeping its
/// shape and clipped to the object's outline. Without it, nothing on the screens, and a dark
/// panel with a screen drawn in it in the operator's window.
fn draw_screen(scene: &mut Scene, placed: Affine, screen: Option<sp_model::Uuid>, rect: SlideRect, outline: &BezPath) {
    let drawn = screen.is_some_and(|wanted| {
        SCREEN_PICTURES.with(|pictures| {
            let pictures = pictures.borrow();
            let Some(picture) = pictures.iter().find(|picture| picture.screen == wanted) else { return false };
            let (w, h) = (f64::from(picture.width.max(1)), f64::from(picture.height.max(1)));
            let scale = (f64::from(rect.w) / w).min(f64::from(rect.h) / h);
            let offset = (
                f64::from(rect.x) + (f64::from(rect.w) - w * scale) / 2.0,
                f64::from(rect.y) + (f64::from(rect.h) - h * scale) / 2.0,
            );
            // Black where a screen of another shape leaves room, as a screen is.
            scene.fill(Fill::NonZero, placed, Color::BLACK, None, outline);
            scene.push_clip_layer(Fill::NonZero, placed, outline);
            scene.append(&picture.scene, Some(placed * Affine::translate(offset) * Affine::scale(scale)));
            scene.pop_layer();
            true
        })
    });
    if drawn || !PLACEHOLDERS.with(std::cell::Cell::get) {
        return;
    }
    let (x, y, w, h) = (f64::from(rect.x), f64::from(rect.y), f64::from(rect.w), f64::from(rect.h));
    scene.fill(Fill::NonZero, placed, Color::from_rgba8(28, 30, 34, 255), None, outline);
    scene.stroke(&Stroke::new(3.0), placed, Color::from_rgba8(90, 94, 102, 255), None, outline);
    // A screen on its stand, in the middle.
    let side = (w.min(h * 16.0 / 9.0) * 0.32).clamp(24.0, 360.0);
    let (sw, sh) = (side, side * 9.0 / 16.0);
    let (cx, cy) = (x + w / 2.0, y + h / 2.0 - sh * 0.1);
    let ink = Color::from_rgba8(130, 136, 146, 255);
    let line = Stroke::new((side / 28.0).max(2.0)).with_join(Join::Round);
    let face = RoundedRect::new(cx - sw / 2.0, cy - sh / 2.0, cx + sw / 2.0, cy + sh / 2.0, side / 30.0);
    scene.stroke(&line, placed, ink, None, &face);
    let mut stand = BezPath::new();
    stand.move_to((cx, cy + sh / 2.0));
    stand.line_to((cx, cy + sh / 2.0 + sh * 0.18));
    stand.move_to((cx - sw * 0.18, cy + sh / 2.0 + sh * 0.18));
    stand.line_to((cx + sw * 0.18, cy + sh / 2.0 + sh * 0.18));
    scene.stroke(&line, placed, ink, None, &stand);
}

/// A screen-picture object's label: its words, small and white, in a dark band across the top
/// of the picture, inside its outline.
fn draw_screen_label(
    scene: &mut Scene,
    fonts: &mut Fonts,
    placed: Affine,
    label: &str,
    template: &sp_model::ThemeTemplate,
    rect: SlideRect,
    outline: &BezPath,
) {
    let Some(base) = template.box_for(None) else { return };
    let size = (rect.h * 0.075).clamp(20.0, 72.0);
    let band = SlideRect { h: (size * 1.6).min(rect.h), ..rect };
    let look = BoxStyle {
        size,
        min_size: size * 0.5,
        weight: 600,
        italic: false,
        fill: Rgba::WHITE,
        align: sp_model::Align::Left,
        valign: VAlign::Middle,
        outline_width: 0.0,
        shadow: false,
        caps: sp_model::Caps::None,
        underline: false,
        strike: false,
        scaling: Scaling::TextDown,
        line_transform: sp_model::LineTransform::None,
        letter_spacing: 0.0,
        margins: [size * 0.6, 0.0, size * 0.6, 0.0],
        line_fill: sp_model::LineFill::default(),
        list: sp_model::ListStyle::None,
        scroll: sp_model::Scroll::None,
        paragraph_spacing: 0.0,
        baseline: 0.0,
        gradient: sp_model::Gradient::default(),
        ..base.clone()
    };
    let (x, y) = (f64::from(band.x), f64::from(band.y));
    scene.push_clip_layer(Fill::NonZero, placed, outline);
    let strip = Rect::new(x, y, x + f64::from(band.w), y + f64::from(band.h));
    scene.fill(Fill::NonZero, placed, Color::from_rgba8(0, 0, 0, 170), None, &strip);
    let words = label.lines().next().unwrap_or_default();
    draw_text_box(scene, fonts, placed, (words, &[], &[]), &look, band, 0.0, None);
    scene.pop_layer();
}

/// Says whether this thread draws a placeholder for a web page box whose page has no picture
/// yet: the operator's window (thumbnails, the editor) does; the screens never do, so the
/// audience sees nothing until the page has loaded and drawn.
pub fn show_placeholders(on: bool) {
    PLACEHOLDERS.with(|placeholders| placeholders.set(on));
}

/// Says whether this thread is drawing the Edit view's slide, where a web page, NDI source or
/// AirPlay box with nothing to show is drawn see-through ([`see_through_placeholder`]; the
/// owner's hand-off, 27 November: "in the editor"). Elsewhere in the operator's window (the
/// thumbnails, the playlist) such a box keeps its plain placeholder: a faint blue panel for a
/// web page, a dashed edge for the others. Only with [`show_placeholders`] on.
pub fn shade_empty_boxes(on: bool) {
    SHADED.with(|shaded| shaded.set(on));
}

/// What a web page box shows in the operator's window in place of its page, when the app says
/// it has a stand-in (a VoxLive screen's free test pattern for its live display, which costs).
static WEB_STAND_IN: std::sync::OnceLock<fn(&str) -> Option<String>> = std::sync::OnceLock::new();

/// Says which address stands in for a web page box's own in the operator's window (thumbnails,
/// the editor); the screens and the Program preview always show the box's own page. Set once.
pub fn set_web_stand_in(stand_in: fn(&str) -> Option<String>) {
    let _ = WEB_STAND_IN.set(stand_in);
}

/// The words of an NDI box's tag in the operator's window, in the app's language: given the
/// source's own name (`None` while none is chosen) and whether it has stopped sending. Without
/// them, English ("NDI · choose a source", "NDI · Camera 1 · not sending").
static NDI_TAG_WORDS: std::sync::OnceLock<fn(Option<&str>, bool) -> String> = std::sync::OnceLock::new();

/// Says how an NDI box's tag is worded in the operator's window (the screens never show it).
/// Set once.
pub fn set_ndi_tag_words(words: fn(Option<&str>, bool) -> String) {
    let _ = NDI_TAG_WORDS.set(words);
}

fn object_web_url(object: &sp_model::Object) -> &str {
    match &object.kind {
        ObjectKind::Web { url } => url,
        _ => "",
    }
}

/// A web page box: the page's newest picture, laid out at the box's size so it fills it; before
/// there is one, nothing on the screens and a placeholder with a globe in the operator's window
/// (a faint blue panel; in the Edit view the see-through one of [`see_through_placeholder`]).
fn draw_web(scene: &mut Scene, placed: Affine, url: &str, rect: SlideRect, outline: &BezPath) {
    let operator = PLACEHOLDERS.with(std::cell::Cell::get);
    // In the operator's window, a stand-in's picture first (its own may cost to open).
    let stand_in = operator.then(|| WEB_STAND_IN.get().and_then(|stand_in| stand_in(url))).flatten();
    for address in stand_in.iter().map(String::as_str).chain([url]) {
        if let Some(picture) = crate::pictures::shown(&crate::web_key(address, rect.w, rect.h)) {
            paint_picture(scene, placed, &picture, ImageFit::Stretch, rect, outline);
            return;
        }
    }
    if !operator {
        return;
    }
    let (x, y, w, h) = (f64::from(rect.x), f64::from(rect.y), f64::from(rect.w), f64::from(rect.h));
    if SHADED.with(std::cell::Cell::get) {
        see_through_placeholder(scene, placed, rect, outline, false);
    } else {
        scene.fill(Fill::NonZero, placed, Color::from_rgba8(40, 56, 84, 110), None, outline);
    }
    scene.stroke(&Stroke::new(3.0), placed, Color::from_rgba8(90, 110, 140, 255), None, outline);
    // A globe in the middle: a circle, its equator and a meridian.
    let radius = (w.min(h) * 0.18).clamp(12.0, 120.0);
    let centre = (x + w / 2.0, y + h / 2.0);
    let ink = Color::from_rgba8(120, 150, 190, 255);
    let line = Stroke::new((radius / 10.0).max(2.0));
    scene.stroke(&line, placed, ink, None, &vello::kurbo::Circle::new(centre, radius));
    scene.stroke(&line, placed, ink, None, &Ellipse::new(centre, (radius * 0.45, radius), 0.0));
    let mut equator = BezPath::new();
    equator.move_to((centre.0 - radius, centre.1));
    equator.line_to((centre.0 + radius, centre.1));
    scene.stroke(&line, placed, ink, None, &equator);
}

/// An NDI source box. On the screens: the source's newest picture, fitted as asked, whole while it
/// is sending and held for two seconds after it stops, then faded out over half a second (and
/// faded back in when it returns); before it has sent anything, nothing. No tag. In the
/// operator's window (the editor, thumbnails): its newest picture with a small tag at its foot;
/// a dashed box where there is none yet (see-through in the Edit view,
/// [`see_through_placeholder`]); an amber one, tagged "not sending", where the source is not
/// there.
#[allow(clippy::too_many_arguments)]
fn draw_ndi(
    scene: &mut Scene,
    fonts: &mut Fonts,
    placed: Affine,
    source: &str,
    fit: ImageFit,
    template: &sp_model::ThemeTemplate,
    rect: SlideRect,
    outline: &BezPath,
) {
    let operator = PLACEHOLDERS.with(std::cell::Cell::get);
    let shown = crate::pictures::ndi_shown(source);
    if !operator {
        paint_ndi_picture(scene, placed, shown, fit, rect, outline);
        return;
    }
    let name = sp_model::ndi_short_name(source);
    let amber = Color::from_rgba8(255, 196, 0, 255);
    let stopped = !source.is_empty() && shown.stopped;
    let chosen = (!source.is_empty()).then_some(name);
    let tag = match NDI_TAG_WORDS.get() {
        Some(words) => words(chosen, stopped),
        None => match chosen {
            None => "NDI \u{b7} choose a source".to_owned(),
            Some(name) if stopped => format!("NDI \u{b7} {name} \u{b7} not sending"),
            Some(name) => format!("NDI \u{b7} {name}"),
        },
    };
    let picture = shown.picture.filter(|_| !stopped);
    match picture {
        Some(picture) => paint_picture(scene, placed, &picture, fit, rect, outline),
        None => {
            let ink = if stopped { amber } else { Color::from_rgba8(150, 150, 156, 255) };
            if SHADED.with(std::cell::Cell::get) {
                see_through_placeholder(scene, placed, rect, outline, stopped);
            } else if stopped {
                scene.fill(Fill::NonZero, placed, Color::from_rgba8(60, 44, 0, 150), None, outline);
            }
            let dashed = Stroke::new(4.0).with_dashes(0.0, [18.0, 12.0]);
            scene.stroke(&dashed, placed, ink, None, outline);
        }
    }
    draw_ndi_tag(scene, fonts, placed, &tag, stopped, template, rect, outline);
}

fn paint_ndi_picture(
    scene: &mut Scene,
    placed: Affine,
    shown: crate::pictures::NdiShown,
    fit: ImageFit,
    rect: SlideRect,
    outline: &BezPath,
) {
    if let Some(picture) = shown.picture.filter(|_| shown.visible > 0.0) {
        if shown.visible < 1.0 {
            scene.push_layer(Fill::NonZero, Mix::Normal, shown.visible, placed, outline);
            paint_picture(scene, placed, &picture, fit, rect, outline);
            scene.pop_layer();
        } else {
            paint_picture(scene, placed, &picture, fit, rect, outline);
        }
    }
}

/// An AirPlay box: on the screens, the mirrored screen's newest picture (held and
/// faded as an NDI source's is when its sender goes) or nothing; in the operator's window, the
/// picture while somebody is showing one, else a dashed box (see-through in the Edit view,
/// [`see_through_placeholder`]), with a tag saying what the box is.
fn draw_mirror(
    scene: &mut Scene,
    fonts: &mut Fonts,
    placed: Affine,
    fit: ImageFit,
    template: &sp_model::ThemeTemplate,
    rect: SlideRect,
    outline: &BezPath,
) {
    let operator = PLACEHOLDERS.with(std::cell::Cell::get);
    let shown = crate::pictures::ndi_shown(crate::pictures::MIRROR_SOURCE);
    if !operator {
        if let Some(picture) = shown.picture.filter(|_| shown.visible > 0.0) {
            if shown.visible < 1.0 {
                scene.push_layer(Fill::NonZero, Mix::Normal, shown.visible, placed, outline);
                paint_picture(scene, placed, &picture, fit, rect, outline);
                scene.pop_layer();
            } else {
                paint_picture(scene, placed, &picture, fit, rect, outline);
            }
        }
        return;
    }
    match shown.picture.filter(|_| !shown.stopped) {
        Some(picture) => paint_picture(scene, placed, &picture, fit, rect, outline),
        None => {
            if SHADED.with(std::cell::Cell::get) {
                see_through_placeholder(scene, placed, rect, outline, false);
            }
            let dashed = Stroke::new(4.0).with_dashes(0.0, [18.0, 12.0]);
            scene.stroke(&dashed, placed, Color::from_rgba8(150, 150, 156, 255), None, outline);
        }
    }
    draw_ndi_tag(scene, fonts, placed, "AirPlay", false, template, rect, outline);
}

/// A web page, NDI source or AirPlay box with nothing to show yet, in the Edit view (the owner,
/// 27 November: "somewhat transparent to see whats behind"): a dark fill at 62% (30, 32,
/// 36), so what is behind it in the layers shows dimmed and what is in front of it is at full
/// strength, with a faint hatch over it as the design draws it: white at 7%, as CSS's
/// `repeating-linear-gradient(45deg, … 0 6%, transparent 6% 12%)`. `stopped` is an NDI source
/// that isn't sending: amber at 10% over the dark fill in place of the hatch.
fn see_through_placeholder(scene: &mut Scene, placed: Affine, rect: SlideRect, outline: &BezPath, stopped: bool) {
    scene.fill(Fill::NonZero, placed, Color::from_rgba8(30, 32, 36, 158), None, outline);
    if stopped {
        scene.fill(Fill::NonZero, placed, Color::from_rgba8(255, 196, 0, 26), None, outline);
        return;
    }
    // The gradient runs from the box's bottom left corner towards its top right, along a line
    // through its middle that is (w + h) / √2 long; its stripes cross that line.
    let (w, h) = (f64::from(rect.w), f64::from(rect.h));
    let length = (w + h) * std::f64::consts::FRAC_1_SQRT_2;
    let middle = (f64::from(rect.x) + w / 2.0, f64::from(rect.y) + h / 2.0);
    let along = Affine::translate(middle)
        * Affine::rotate(-std::f64::consts::FRAC_PI_4)
        * Affine::translate((-length / 2.0, 0.0));
    let (stripe, every) = (length * 0.06, length * 0.12);
    let mut stripes = BezPath::new();
    let mut at = 0.0;
    while at < length {
        stripes.move_to((at, -length));
        stripes.line_to((at + stripe, -length));
        stripes.line_to((at + stripe, length));
        stripes.line_to((at, length));
        stripes.close_path();
        at += every;
    }
    scene.push_clip_layer(Fill::NonZero, placed, outline);
    scene.fill(Fill::NonZero, placed * along, Color::from_rgba8(255, 255, 255, 18), None, &stripes);
    scene.pop_layer();
}

/// A small tag at the foot of an NDI box, on a dark strip, amber when the source is not sending.
#[allow(clippy::too_many_arguments)]
fn draw_ndi_tag(
    scene: &mut Scene,
    fonts: &mut Fonts,
    placed: Affine,
    tag: &str,
    amber: bool,
    template: &sp_model::ThemeTemplate,
    rect: SlideRect,
    outline: &BezPath,
) {
    let Some(base) = template.box_for(None) else { return };
    let size = (rect.h * 0.032).clamp(18.0, 30.0);
    let margin = size * 0.5;
    let width = (tag.chars().count() as f32 * size * 0.62 + size * 1.2).min(rect.w - margin * 2.0);
    let height = size * 1.6;
    let band = SlideRect { x: rect.x + margin, y: rect.y + rect.h - height - margin, w: width, h: height };
    let look = BoxStyle {
        size,
        min_size: size * 0.5,
        weight: 500,
        italic: false,
        fill: if amber { Rgba { r: 255, g: 196, b: 0, a: 255 } } else { Rgba::WHITE },
        align: sp_model::Align::Left,
        valign: VAlign::Middle,
        outline_width: 0.0,
        shadow: false,
        caps: sp_model::Caps::None,
        underline: false,
        strike: false,
        scaling: Scaling::TextDown,
        line_transform: sp_model::LineTransform::None,
        letter_spacing: 0.0,
        margins: [size * 0.5, 0.0, size * 0.5, 0.0],
        line_fill: sp_model::LineFill::default(),
        list: sp_model::ListStyle::None,
        scroll: sp_model::Scroll::None,
        paragraph_spacing: 0.0,
        baseline: 0.0,
        gradient: sp_model::Gradient::default(),
        ..base.clone()
    };
    let (x, y) = (f64::from(band.x), f64::from(band.y));
    scene.push_clip_layer(Fill::NonZero, placed, outline);
    let strip = RoundedRect::new(x, y, x + f64::from(band.w), y + f64::from(band.h), f64::from(size * 0.3));
    scene.fill(Fill::NonZero, placed, Color::from_rgba8(0, 0, 0, 190), None, &strip);
    draw_text_box(scene, fonts, placed, (tag, &[], &[]), &look, band, 0.0, None);
    scene.pop_layer();
}

/// A picture object's picture in its place, fitted as it says. A picture that can't be read is
/// drawn as a grey box with a cross, so it can still be seen, moved and deleted.
fn draw_picture(scene: &mut Scene, placed: Affine, file: &str, fit: ImageFit, rect: SlideRect, outline: &BezPath) {
    let (x, y, w, h) = (f64::from(rect.x), f64::from(rect.y), f64::from(rect.w), f64::from(rect.h));
    // How large it is drawn, in pixels, says whether a small copy will do.
    let [a, b, ..] = placed.as_coeffs();
    let drawn = w.max(h) * a.hypot(b);
    let Some(picture) = crate::pictures::picture_at(file, drawn) else {
        // One being read for the screens shows nothing until it is there.
        if crate::pictures::coming(file) {
            return;
        }
        scene.fill(Fill::NonZero, placed, Color::from_rgba8(90, 90, 96, 255), None, outline);
        let mut cross = BezPath::new();
        cross.move_to((x, y));
        cross.line_to((x + w, y + h));
        cross.move_to((x + w, y));
        cross.line_to((x, y + h));
        // Inside the outline, so a picture cut to a circle is a grey circle with its cross.
        scene.push_clip_layer(Fill::NonZero, placed, outline);
        scene.stroke(&Stroke::new(4.0), placed, Color::from_rgba8(150, 150, 156, 255), None, &cross);
        scene.pop_layer();
        return;
    };
    paint_picture(scene, placed, &picture, fit, rect, outline);
}

/// A picture drawn in a place, fitted as asked and clipped to the outline.
fn paint_picture(
    scene: &mut Scene,
    placed: Affine,
    picture: &Picture,
    fit: ImageFit,
    rect: SlideRect,
    outline: &BezPath,
) {
    let (x, y, w, h) = (f64::from(rect.x), f64::from(rect.y), f64::from(rect.w), f64::from(rect.h));
    let (pic_w, pic_h) = (f64::from(picture.width()), f64::from(picture.height()));
    let (scale_x, scale_y) = match fit {
        ImageFit::Fit => {
            let scale = (w / pic_w).min(h / pic_h);
            (scale, scale)
        }
        ImageFit::Fill => {
            let scale = (w / pic_w).max(h / pic_h);
            (scale, scale)
        }
        ImageFit::Stretch => (w / pic_w, h / pic_h),
    };
    let offset = (x + (w - pic_w * scale_x) / 2.0, y + (h - pic_h * scale_y) / 2.0);
    scene.push_clip_layer(Fill::NonZero, placed, outline);
    scene.draw_image(&picture.image, placed * Affine::translate(offset) * Affine::scale_non_uniform(scale_x, scale_y));
    scene.pop_layer();
}

/// A box made as tall as its text at the text's own size (inside its margins), about its middle.
fn fitted_container(fonts: &mut Fonts, words: Wording, style: &BoxStyle, rect: SlideRect) -> SlideRect {
    // (Columns are filled to the foot of the box as it is.)
    if style.columns.is_some() {
        return rect;
    }
    let own = sp_model::paragraphs::drawn(words.2, words.0, style);
    let look = sp_model::paragraphs::look_of_words(own, style);
    let drawn = look.drawn(words.0, words.1, false);
    let (text, spans) = (&*drawn.text, &*drawn.spans);
    let lines = Lines::new(fonts, (text, spans, own), style);
    let [left, top, right, bottom] = style.margins.map(|margin| margin.max(0.0));
    let width = (rect.w - left - right).max(1.0);
    let height = lines.lay_out(fonts, (text, spans), style, style.size, Some(width)).height + top + bottom;
    SlideRect { y: rect.y + (rect.h - height) / 2.0, h: height.max(1.0), ..rect }
}

/// The outline a picture is cut to, as the bounds of a rounded rectangle and its corners'
/// radius, in slide units: its whole place; a circle as wide as the place's shorter side, in
/// its middle (a square with corners of half its side); or its place with rounded corners. The
/// renderer clips to it with soft (anti-aliased) edges, and what is outside stays clear, so a
/// see-through screen's key follows the circle too.
fn picture_outline(mask: ImageMask, corner: Option<f32>, rect: SlideRect) -> (Rect, f64) {
    let (x, y, w, h) = (f64::from(rect.x), f64::from(rect.y), f64::from(rect.w), f64::from(rect.h));
    match mask {
        ImageMask::None => (Rect::new(x, y, x + w, y + h), 0.0),
        ImageMask::Circle => {
            let side = w.min(h).max(0.0);
            let (left, top) = (x + (w - side) / 2.0, y + (h - side) / 2.0);
            (Rect::new(left, top, left + side, top + side), side / 2.0)
        }
        ImageMask::Rounded => (Rect::new(x, y, x + w, y + h), rounded_radius(w, h, corner)),
    }
}

fn rounded_radius(w: f64, h: f64, corner: Option<f32>) -> f64 {
    // Keep the same default radius for shapes saved before corners could be set.
    w.min(h) * corner.map_or(0.12, |corner| f64::from(corner.clamp(0.0, Shape::CORNER_MOST)))
}

fn box_path(bounds: Rect, radius: f64) -> BezPath {
    if radius > 0.0 { RoundedRect::from_rect(bounds, radius).to_path(0.1) } else { bounds.to_path(0.1) }
}

/// A shape filling a place on the slide, as a path in slide units. `corner` is what a rounded
/// rectangle sets for its corners, a share of its shorter side (the `corner` of
/// [`ObjectKind::Shape`]): with none set it has its usual corner, and set to 0 it is drawn as a
/// plain rectangle.
fn shape_path(shape: Shape, corner: Option<f32>, rect: SlideRect) -> BezPath {
    let (x, y, w, h) = (f64::from(rect.x), f64::from(rect.y), f64::from(rect.w), f64::from(rect.h));
    let bounds = Rect::new(x, y, x + w, y + h);
    match (shape, shape.corners()) {
        (_, Some(points)) => {
            let mut path = BezPath::new();
            for (index, (px, py)) in points.into_iter().enumerate() {
                let point = (x + px * w, y + py * h);
                if index == 0 {
                    path.move_to(point);
                } else {
                    path.line_to(point);
                }
            }
            path.close_path();
            path
        }
        (Shape::Ellipse, None) => Ellipse::from_rect(bounds).to_path(0.1),
        (_, None) => box_path(bounds, rounded_radius(w, h, corner)),
    }
}

/// One picture fading into another: `from` with `to` over it, `amount` of the way in (0 is
/// all `from`, 1 is all `to`). Both must have been built for a target of this size.
pub fn cross_fade(from: &Scene, to: &Scene, amount: f32, target_w: u32, target_h: u32) -> Scene {
    let mut scene = from.clone();
    let whole = Rect::new(0.0, 0.0, f64::from(target_w), f64::from(target_h));
    scene.push_layer(Fill::NonZero, Mix::Normal, amount.clamp(0.0, 1.0), Affine::IDENTITY, &whole);
    scene.append(to, None);
    scene.pop_layer();
    scene
}

/// Whether a transition of this kind may be drawn from textures of its two pictures (see
/// [`Painter::cache_whole`](crate::Painter::cache_whole)), blended by [`transition`]. The kinds
/// that only fade, or show one picture through a clip, put each texel where the picture had it;
/// the ones that move or scale a picture sample the texture between texels, a little softer than
/// drawing the slide again at the new place.
pub fn fade_cacheable(kind: sp_model::TransitionKind) -> bool {
    use sp_model::TransitionKind as K;
    matches!(
        kind,
        K::Dissolve
            | K::Fade
            | K::FadeBlack
            | K::FadeWhite
            | K::Wipe
            | K::Split
            | K::Iris
            | K::Clock
            | K::Blinds
            | K::Checkerboard
    )
}

/// One picture giving way to another by a transition, `amount` of the way through (0 is all
/// `from`, 1 is all `to`). Both must have been built for a target of this size.
pub fn transition(
    kind: sp_model::TransitionKind,
    direction: sp_model::Direction,
    from: &Scene,
    to: &Scene,
    amount: f32,
    target_w: u32,
    target_h: u32,
) -> Scene {
    use sp_model::TransitionKind as K;
    let a = f64::from(amount.clamp(0.0, 1.0));
    let (w, h) = (f64::from(target_w), f64::from(target_h));
    let whole = Rect::new(0.0, 0.0, w, h);
    let (dx, dy) = direction.travel();
    // Where the new picture starts, off the screen on the side it comes from.
    let away = (-dx * w, -dy * h);
    let mut scene = Scene::new();
    scene.fill(Fill::NonZero, Affine::IDENTITY, Color::BLACK, None, &whole);
    match kind {
        K::Cut => scene.append(to, None),
        K::Dissolve => return cross_fade(from, to, amount, target_w, target_h),
        K::FadeBlack | K::FadeWhite => {
            let through = if kind == K::FadeBlack { Color::BLACK } else { Color::WHITE };
            if a < 0.5 {
                scene.append(from, None);
                scene.push_layer(Fill::NonZero, Mix::Normal, (a * 2.0) as f32, Affine::IDENTITY, &whole);
                scene.fill(Fill::NonZero, Affine::IDENTITY, through, None, &whole);
            } else {
                scene.fill(Fill::NonZero, Affine::IDENTITY, through, None, &whole);
                scene.push_layer(Fill::NonZero, Mix::Normal, ((a - 0.5) * 2.0) as f32, Affine::IDENTITY, &whole);
                scene.append(to, None);
            }
            scene.pop_layer();
        }
        K::Fade => {
            // Each fades on its own over black, so the middle is darker than a dissolve.
            scene.push_layer(Fill::NonZero, Mix::Normal, (1.0 - a) as f32, Affine::IDENTITY, &whole);
            scene.append(from, None);
            scene.pop_layer();
            scene.push_layer(Fill::NonZero, Mix::Normal, a as f32, Affine::IDENTITY, &whole);
            scene.append(to, None);
            scene.pop_layer();
        }
        K::Push => {
            scene.append(from, Some(Affine::translate((dx * w * a, dy * h * a))));
            scene.append(to, Some(Affine::translate((away.0 * (1.0 - a), away.1 * (1.0 - a)))));
        }
        K::MoveIn => {
            scene.append(from, None);
            scene.append(to, Some(Affine::translate((away.0 * (1.0 - a), away.1 * (1.0 - a)))));
        }
        K::Reveal => {
            scene.append(to, None);
            scene.append(from, Some(Affine::translate((dx * w * a, dy * h * a))));
        }
        K::FlyIn => {
            // In from the side, growing from small to full size as it lands.
            scene.append(from, None);
            let size = about_middle(w, h, Affine::scale(0.5 + 0.5 * a));
            let travel = Affine::translate((away.0 * (1.0 - a), away.1 * (1.0 - a)));
            scene.append(to, Some(travel * size));
        }
        K::ZoomIn => {
            // Grows from the middle of the side it comes from as it fades in.
            scene.append(from, None);
            let anchor = (w / 2.0 - dx * w / 2.0, h / 2.0 - dy * h / 2.0);
            let grow =
                Affine::translate(anchor) * Affine::scale(0.6 + 0.4 * a) * Affine::translate((-anchor.0, -anchor.1));
            scene.push_layer(Fill::NonZero, Mix::Normal, a as f32, Affine::IDENTITY, &whole);
            scene.append(to, Some(grow));
            scene.pop_layer();
        }
        K::Swap => {
            // The old steps back and away; the new comes forward from the other side.
            let back = Affine::translate((dx * w * 0.5 * a, dy * h * 0.5 * a))
                * about_middle(w, h, Affine::scale(1.0 - 0.3 * a));
            scene.push_layer(Fill::NonZero, Mix::Normal, (1.0 - a) as f32, Affine::IDENTITY, &whole);
            scene.append(from, Some(back));
            scene.pop_layer();
            let forward = Affine::translate((away.0 * 0.5 * (1.0 - a), away.1 * 0.5 * (1.0 - a)))
                * about_middle(w, h, Affine::scale(0.7 + 0.3 * a));
            scene.push_layer(Fill::NonZero, Mix::Normal, a as f32, Affine::IDENTITY, &whole);
            scene.append(to, Some(forward));
            scene.pop_layer();
        }
        K::Wipe => {
            scene.append(from, None);
            // The edge sweeps the way the new picture travels.
            let uncovered = match direction {
                sp_model::Direction::FromLeft => Rect::new(0.0, 0.0, w * a, h),
                sp_model::Direction::FromRight => Rect::new(w * (1.0 - a), 0.0, w, h),
                sp_model::Direction::FromTop => Rect::new(0.0, 0.0, w, h * a),
                sp_model::Direction::FromBottom => Rect::new(0.0, h * (1.0 - a), w, h),
            };
            scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &uncovered);
            scene.append(to, None);
            scene.pop_layer();
        }
        K::Iris => {
            scene.append(from, None);
            let reach = (w * w + h * h).sqrt() / 2.0;
            let circle = Ellipse::new((w / 2.0, h / 2.0), (reach * a, reach * a), 0.0);
            scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &circle);
            scene.append(to, None);
            scene.pop_layer();
        }
        K::Door => {
            scene.append(to, None);
            let across = dx != 0.0;
            let (first, second, apart) = if across {
                (Rect::new(0.0, 0.0, w / 2.0, h), Rect::new(w / 2.0, 0.0, w, h), (w / 2.0 * a, 0.0))
            } else {
                (Rect::new(0.0, 0.0, w, h / 2.0), Rect::new(0.0, h / 2.0, w, h), (0.0, h / 2.0 * a))
            };
            for (half, sign) in [(first, -1.0), (second, 1.0)] {
                let moved = Affine::translate((apart.0 * sign, apart.1 * sign));
                scene.push_clip_layer(Fill::NonZero, moved, &half);
                scene.append(from, Some(moved));
                scene.pop_layer();
            }
        }
        K::Split => {
            scene.append(from, None);
            let open = if dx != 0.0 {
                Rect::new(w / 2.0 * (1.0 - a), 0.0, w / 2.0 * (1.0 + a), h)
            } else {
                Rect::new(0.0, h / 2.0 * (1.0 - a), w, h / 2.0 * (1.0 + a))
            };
            scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &open);
            scene.append(to, None);
            scene.pop_layer();
        }
        K::Flip => {
            // Edge-on halfway: the old picture narrows to a line, then the new one widens from it.
            let (picture, open) = if a < 0.5 { (from, 1.0 - a * 2.0) } else { (to, a * 2.0 - 1.0) };
            let squeeze = if dx != 0.0 {
                Affine::scale_non_uniform(open.max(0.0001), 1.0)
            } else {
                Affine::scale_non_uniform(1.0, open.max(0.0001))
            };
            scene.append(picture, Some(about_middle(w, h, squeeze)));
        }
        K::Clock => {
            scene.append(from, None);
            let reach = (w * w + h * h).sqrt();
            let hand = CircleSegment::new(
                (w / 2.0, h / 2.0),
                reach,
                0.0,
                -std::f64::consts::FRAC_PI_2,
                a * std::f64::consts::TAU,
            );
            scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &hand.to_path(0.1));
            scene.append(to, None);
            scene.pop_layer();
        }
        K::Blinds | K::Checkerboard => {
            scene.append(from, None);
            let uncovered = strips(kind == K::Blinds, direction, a, w, h);
            scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &uncovered);
            scene.append(to, None);
            scene.pop_layer();
        }
    }
    scene
}

/// A change made about the middle of a target of this size, not its corner.
fn about_middle(w: f64, h: f64, change: Affine) -> Affine {
    Affine::translate((w / 2.0, h / 2.0)) * change * Affine::translate((-w / 2.0, -h / 2.0))
}

/// The part uncovered so far, `a` of the way through: by blinds (strips side by side, each
/// opening the way the picture travels), or by a checkerboard (every other square opening in
/// the first half of the time, the rest in the second).
fn strips(blinds: bool, direction: sp_model::Direction, a: f64, w: f64, h: f64) -> BezPath {
    let (dx, dy) = direction.travel();
    let across = dx != 0.0;
    let forward = if across { dx > 0.0 } else { dy > 0.0 };
    let mut path = BezPath::new();
    // A rectangle `t` of the way to covering `cell`, growing the way the picture travels.
    let mut grow = |cell: Rect, t: f64| {
        let t = t.clamp(0.0, 1.0);
        if t <= 0.0 {
            return;
        }
        let part = match (across, forward) {
            (true, true) => Rect::new(cell.x0, cell.y0, cell.x0 + cell.width() * t, cell.y1),
            (true, false) => Rect::new(cell.x1 - cell.width() * t, cell.y0, cell.x1, cell.y1),
            (false, true) => Rect::new(cell.x0, cell.y0, cell.x1, cell.y0 + cell.height() * t),
            (false, false) => Rect::new(cell.x0, cell.y1 - cell.height() * t, cell.x1, cell.y1),
        };
        path.extend(part.path_elements(0.1));
    };
    if blinds {
        const COUNT: usize = 8;
        for at in 0..COUNT {
            let (f, g) = (at as f64 / COUNT as f64, (at + 1) as f64 / COUNT as f64);
            let cell = if across { Rect::new(w * f, 0.0, w * g, h) } else { Rect::new(0.0, h * f, w, h * g) };
            grow(cell, a);
        }
    } else {
        const COLUMNS: usize = 8;
        const ROWS: usize = 6;
        for row in 0..ROWS {
            for column in 0..COLUMNS {
                let cell = Rect::new(
                    w * column as f64 / COLUMNS as f64,
                    h * row as f64 / ROWS as f64,
                    w * (column + 1) as f64 / COLUMNS as f64,
                    h * (row + 1) as f64 / ROWS as f64,
                );
                let second = (row + column) % 2 == 1;
                grow(cell, if second { a * 2.0 - 1.0 } else { a * 2.0 });
            }
        }
    }
    path
}

/// Where an object sits on its slide, in slide units: its own place if it has one, otherwise
/// the theme's place for its role. The editor uses this to find and outline objects.
pub fn object_frame(slide: &Slide, object: &Object, theme: &Theme) -> SlideRect {
    object.frame.unwrap_or_else(|| theme.place_on(slide, object.role.as_ref()))
}

pub(crate) fn lay_out(
    fonts: &mut Fonts,
    text: &str,
    spans: &[TextSpan],
    style: &BoxStyle,
    size: f32,
    width: f32,
) -> Layout<Ink> {
    lay_out_within(fonts, text, spans, style, size, Some(width))
}

/// A box's words, the looks some of them have ([`TextSpan`]) and those its lines have
/// ([`sp_model::paragraphs`]).
pub(crate) type Wording<'a> = (&'a str, &'a [TextSpan], &'a [ParagraphStyle]);

/// Words laid out: the layout, how much room they take, and the marks before their lines.
pub(crate) struct Block {
    pub layout: Layout<Ink>,
    height: f32,
    width: f32,
    marks: Vec<Mark>,
    columns: Vec<columns::Column>,
}

/// The mark before a line that has a look of its own: laid out by itself, never in the words.
pub(crate) struct Mark {
    layout: Layout<Ink>,
    /// The picture drawn in its place, and how wide and high it is.
    picture: Option<(Picture, [f32; 2])>,
    /// The line of the words it is before, from 0.
    line: usize,
    /// Its place in the words' layout: where it starts, and its baseline.
    x: f32,
    baseline: f32,
}

/// The looks of a box's lines, with what their marks say and how wide those are at the box's own
/// size. With none, words are laid out as the box has them, all at once.
struct Lines<'a> {
    own: &'a [ParagraphStyle],
    marks: Vec<Option<Sign>>,
}

/// What a mark says and how it looks, how wide it is at the box's own size, and how wide with the
/// room it has where nothing says how much.
struct Sign {
    says: String,
    look: Vec<TextSpan>,
    alone: f32,
    roomy: f32,
    /// The picture in place of what it says, and how wide and high that is at the box's own size.
    picture: Option<(Picture, [f32; 2])>,
}

/// How high a picture before a line is, against the letters after it. It stands on their baseline.
const PICTURE_MARK: f32 = 0.7;

impl<'a> Lines<'a> {
    /// `words` as they are drawn, without marks in them; `style` as the box has it, with its list.
    fn new(fonts: &mut Fonts, (text, spans, own): Wording<'a>, style: &BoxStyle) -> Lines<'a> {
        let mut starts = 0;
        let marks = sp_model::paragraphs::marks(own, text, style.list)
            .into_iter()
            .zip(text.split('\n').zip(own))
            .map(|(mark, (line, own))| {
                let first = starts + line.chars().take_while(|c| c.is_whitespace()).count();
                starts += line.chars().count() + 1;
                let mark = mark?;
                // (A sign is taken from the slides' own typeface: few others have it.)
                let sign = mark.chars().any(|c| matches!(c, '\u{2023}' | '\u{2190}'..='\u{27bf}'));
                let family = sign.then(|| sp_model::DEFAULT_FONT_FAMILY.to_owned());
                // It looks as the first word after it does, but for lines drawn along that, what
                // only words have, and a colour and size of its own.
                let word = sp_model::style_at(spans, first);
                let own_look = sign || own.marker_color.is_some() || own.marker_size.is_some();
                let other = own_look || word.is_some() || style.underline || style.strike;
                let word = word.map(SpanStyle::without_word_looks).unwrap_or_default();
                let word_size = word.size;
                let size = own.marker_size.map(|share| word.size.unwrap_or(style.size) * share);
                let look = other.then(|| SpanStyle {
                    font_family: family.or(word.font_family),
                    size: size.or(word.size),
                    fill: own.marker_color.or(word.fill),
                    underline: Some(false),
                    strike: Some(false),
                    ..word
                });
                let look: Vec<TextSpan> =
                    look.into_iter().map(|look| TextSpan::new(0, mark.chars().count(), look)).collect();
                // The two spaces are the room a mark has had since boxes had lists.
                let [alone, roomy] = [mark.clone(), format!("{mark}  ")]
                    .map(|mark| lay_out_within(fonts, &mark, &look, style, style.size, None).full_width());
                let dot = own.list.unwrap_or(style.list) == sp_model::ListStyle::Bullets;
                let picture = own.marker_picture.as_ref().filter(|_| dot).and_then(|own| {
                    let high = PICTURE_MARK * size.or(word_size).unwrap_or(style.size);
                    let wide = high * own.width() as f32 / own.height() as f32;
                    Some((crate::pictures::mark_picture(own)?, [wide, high]))
                });
                let (alone, roomy) = match &picture {
                    Some((_, [wide, _])) => (*wide, wide + roomy - alone),
                    None => (alone, roomy),
                };
                Some(Sign { says: mark, look, alone, roomy, picture })
            })
            .collect();
        Lines { own, marks }
    }

    /// Lays the words out at a size, wrapped at `width`.
    fn lay_out(
        &self,
        fonts: &mut Fonts,
        (text, spans): (&str, &[TextSpan]),
        style: &BoxStyle,
        size: f32,
        width: Option<f32>,
    ) -> Block {
        if self.own.is_empty() {
            let layout = lay_out_within(fonts, text, spans, style, size, width);
            return Block {
                height: layout.height() + gaps_total(text, style, size),
                width: layout.width(),
                marks: Vec::new(),
                columns: Vec::new(),
                layout,
            };
        }
        let mut layout = shape(fonts, text, spans, self.own, style, size);
        let scale = size / style.size.max(1.0);
        let full = width.unwrap_or(f32::MAX);
        let align = |own: &ParagraphStyle| if width.is_some() { own.align.unwrap_or(style.align) } else { Align::Left };
        // The layout has one alignment, which only spreads words: a line's side is where it is put.
        let spread = self.own.iter().any(|own| align(own) == Align::Justify);
        let whole = if spread { Alignment::Justify } else { Alignment::Left };
        layout.set_alignment(whole, AlignmentOptions { align_when_overflowing: true, ..AlignmentOptions::default() });
        // Words that run from right to left have their mark on the right, and are set in from there.
        let to_left = layout.is_rtl() && full < f32::MAX;
        let mut placed: Vec<(usize, f32, f32)> = Vec::new();
        let (mut at, mut first) = (0, true);
        // Where the rows of the paragraph at hand start, and the room it wants under it.
        let (mut words_from, mut after) = (0.0, 0.0);
        let (mut widest, mut bottom) = (0.0_f32, 0.0_f32);
        // The room above blank lines at the end isn't counted, as in [`gaps_total`].
        let (last, mut spare) = (text.trim_end().matches('\n').count(), 0.0);
        let mut rows = layout.break_lines();
        rows.state_mut().set_layout_max_advance(full);
        while let Some(own) = self.own.get(at) {
            let mark = self.marks.get(at).and_then(Option::as_ref);
            // The first row starts at its mark, or hangs out, or is set further in.
            let (mut row_from, mut mark_room) = (words_from, 0.0);
            if first && !own.continued {
                let indent = own.indent.unwrap_or(0.0) * scale;
                words_from = indent;
                row_from = indent - own.hang.unwrap_or(0.0) * scale;
                if let Some(sign) = mark {
                    let roomy = sign.roomy * scale;
                    if own.hang.is_none() {
                        words_from = indent + roomy;
                    }
                    // Words never start on their mark, however little room it is given.
                    mark_room = words_from - row_from;
                    if mark_room < sign.alone * scale {
                        // (Words start right after a picture.)
                        mark_room = if sign.picture.is_some() { sign.alone * scale } else { roomy };
                    }
                }
                if at > 0 {
                    let gap = after + own.before.unwrap_or(style.paragraph_spacing.max(0.0)) * scale;
                    let y = rows.committed_y() + f64::from(gap);
                    rows.state_mut().set_line_y(y);
                    spare += if at > last { gap } else { 0.0 };
                }
                after = own.after.unwrap_or(0.0) * scale;
            }
            let from = row_from + mark_room;
            let room = if full < f32::MAX { (full - from).max(1.0) } else { f32::MAX };
            let left = if to_left { 0.0 } else { from };
            rows.state_mut().set_line_x(left);
            rows.state_mut().set_line_max_advance(room);
            let before = rows.state().clone();
            let Some(mut row) = next_row(&mut rows) else { break };
            let long = row.metrics.advance - row.metrics.hanging_advance;
            let share = match align(own) {
                Align::Left | Align::Justify => 0.0,
                Align::Center => 0.5,
                Align::Right => 1.0,
            };
            let aside = (room - long) * share;
            if share > 0.0 {
                rows.revert_to(before);
                rows.state_mut().set_line_x(left + aside);
                let Some(again) = next_row(&mut rows) else { break };
                row = again;
            }
            if spread && align(own) != Align::Justify {
                rows.set_prior_line_width(long);
            }
            if mark.is_some() && first && !own.continued {
                let aside = if share > 0.0 { aside } else { 0.0 };
                let wide = self.marks[at].as_ref().map_or(0.0, |sign| sign.alone * scale);
                let x = if to_left { aside + long + mark_room - wide } else { row_from + aside };
                placed.push((at, x, row.metrics.baseline));
            }
            widest = widest.max(from + long);
            bottom = row.metrics.block_max_coord;
            first = row.reason == parley::BreakReason::Explicit;
            at += usize::from(first);
        }
        rows.finish();
        let marks = placed
            .into_iter()
            .filter_map(|(line, x, baseline)| {
                let sign = self.marks.get(line)?.as_ref()?;
                let layout = lay_out_within(fonts, &sign.says, &sign.look, style, size, None);
                let picture =
                    sign.picture.as_ref().map(|(picture, size)| (picture.clone(), size.map(|side| side * scale)));
                Some(Mark { layout, picture, line, x, baseline })
            })
            .collect();
        Block { layout, height: bottom - spare, width: widest, marks, columns: Vec::new() }
    }
}

/// The next line of a layout being broken into lines.
fn next_row(rows: &mut parley::BreakLines<'_, Ink>) -> Option<parley::LineBreakData> {
    match rows.break_next()? {
        parley::YieldData::LineBreak(row) => Some(row),
        // Neither is ever asked for.
        parley::YieldData::MaxHeightExceeded(_) | parley::YieldData::FloatedBox(_) => None,
    }
}

/// Lays text out at a size, wrapping it at `width`, or on lines as long as they are with `None`.
/// `spans` (counted in the characters of `text`) set their own look over the box's; their sizes
/// and the spacing between letters grow and shrink with `size` as the box's own do.
pub(crate) fn lay_out_within(
    fonts: &mut Fonts,
    text: &str,
    spans: &[TextSpan],
    style: &BoxStyle,
    size: f32,
    width: Option<f32>,
) -> Layout<Ink> {
    let mut layout = shape(fonts, text, spans, &[], style, size);
    let alignment = match style.align {
        Align::Left => Alignment::Left,
        Align::Center => Alignment::Center,
        Align::Right => Alignment::Right,
        Align::Justify => Alignment::Justify,
    };
    // Lines wider than the box (one very long word) stay centred instead of jumping left.
    layout.set_alignment(alignment, AlignmentOptions { align_when_overflowing: true, ..AlignmentOptions::default() });
    layout.break_all_lines(width);
    layout
}

/// The words' letters at a size, not yet on lines.
fn shape(
    fonts: &mut Fonts,
    text: &str,
    spans: &[TextSpan],
    own: &[ParagraphStyle],
    style: &BoxStyle,
    size: f32,
) -> Layout<Ink> {
    fonts.starting_layout();
    let mut builder = fonts.layout_cx.ranged_builder(&mut fonts.font_cx, text, 1.0, true);
    let line_height = |height: f32| StyleProperty::LineHeight(LineHeight::FontSizeRelative(height.clamp(0.5, 4.0)));
    // What a layout has for all its words is the least each of its lines is high. With looks of their
    // own, lines are as high as they themselves say.
    builder.push_default(StyleProperty::FontSize(if own.is_empty() { size } else { 1.0 }));
    builder.push_default(StyleProperty::FontWeight(FontWeight::new(f32::from(style.weight))));
    if style.italic {
        builder.push_default(StyleProperty::FontStyle(parley::FontStyle::Italic));
    }
    builder.push_default(StyleProperty::Underline(style.underline));
    builder.push_default(StyleProperty::Strikethrough(style.strike));
    builder.push_default(line_height(if own.is_empty() { style.line_height } else { 0.5 }));
    // Letter spacing is set at the box's font size; text shrunk to fit keeps it in proportion.
    if style.letter_spacing != 0.0 {
        builder.push_default(StyleProperty::LetterSpacing(style.letter_spacing * size / style.size.max(1.0)));
    }
    builder.push_default(StyleProperty::FontFamily(style.font_family.as_str().into()));
    let scale = size / style.size.max(1.0);
    if !own.is_empty() {
        builder.push(StyleProperty::FontSize(size), 0..text.len());
        let mut start = 0;
        for (line, own) in text.split_inclusive('\n').zip(own) {
            let range = start..start + line.len();
            start = range.end;
            builder.push(line_height(own.line_height.unwrap_or(style.line_height)), range);
        }
    }
    for (range, own) in sp_model::byte_ranges(text, spans) {
        if let Some(family) = &own.font_family {
            builder.push(StyleProperty::FontFamily(family.as_str().into()), range.clone());
        }
        word_looks::push_size(&mut builder, range.clone(), own, size, scale);
        if let Some(weight) = own.weight {
            builder.push(StyleProperty::FontWeight(FontWeight::new(f32::from(weight))), range.clone());
        }
        if let Some(italic) = own.italic {
            let slant = if italic { parley::FontStyle::Italic } else { parley::FontStyle::Normal };
            builder.push(StyleProperty::FontStyle(slant), range.clone());
        }
        if let Some(underline) = own.underline {
            builder.push(StyleProperty::Underline(underline), range.clone());
        }
        if let Some(strike) = own.strike {
            builder.push(StyleProperty::Strikethrough(strike), range.clone());
        }
        if own.fill.is_some() || own.highlight.is_some() {
            builder.push(StyleProperty::Brush(Ink { fill: own.fill, highlight: own.highlight }), range);
        }
    }
    builder.build(text)
}

/// How fast scrolling text moves, in slide units a second.
const SCROLL_SPEED: f32 = 160.0;

/// Where scrolling text starts along its way, `time` seconds after it was put on: it moves by
/// `SCROLL_SPEED`, and once it has gone right out of the box it comes back in from the other
/// side. `room` is the box's length that way, `length` the text's. At time 0 it is where it
/// starts, at the box's start.
fn scrolled(way: sp_model::Scroll, time: f32, room: f32, length: f32) -> f32 {
    let lap = (room + length).max(1.0);
    let gone = (time.max(0.0) * SCROLL_SPEED) % lap;
    match way {
        // Moving towards the start: out past the start, then back in at the end.
        sp_model::Scroll::Left | sp_model::Scroll::Up => {
            if gone <= length {
                -gone
            } else {
                room - (gone - length)
            }
        }
        // Moving towards the end: out past the end, then back in at the start.
        sp_model::Scroll::Right | sp_model::Scroll::Down | sp_model::Scroll::None => {
            if gone <= room {
                gone
            } else {
                -(lap - gone)
            }
        }
    }
}

/// True when a slide has text that scrolls, so it is drawn again at each refresh.
pub fn scrolls(slide: &Slide, theme: &Theme) -> bool {
    // Words left off the screen are not drawn, so they never scroll there.
    let slide = theme.shown(slide);
    slide.objects.iter().filter(|object| !object.hidden).any(|object| match &object.kind {
        ObjectKind::Text { style, .. } => theme
            .text_style_on(&slide, object.role.as_ref(), style)
            .is_some_and(|look| look.scroll != sp_model::Scroll::None),
        _ => false,
    })
}

/// The same for the texts of the slide's layout that are drawn with it ([`layout_objects`]): not
/// for a prop, which is drawn without its layout's.
pub fn scrolls_in_layout(slide: &Slide, theme: &Theme) -> bool {
    let Some(template) = theme.template_for(slide) else { return false };
    template
        .objects
        .iter()
        .filter(|object| !object.hidden && !slide.objects.iter().any(|own| own.id == object.id))
        .map(|object| slide.layout_filled.iter().find(|filled| filled.id == object.id).unwrap_or(object))
        .filter(|object| !object.hidden)
        .any(|object| match &object.kind {
            ObjectKind::Text { style, .. } => template
                .text_style(object.role.as_ref(), style)
                .is_some_and(|look| look.scroll != sp_model::Scroll::None),
            _ => false,
        })
}

/// Lays the text out at the style's size, shrinking in small steps until it fits the box's
/// height or reaches the smallest allowed size. Returns the layout and whether it still
/// overflows.
fn fit(fonts: &mut Fonts, (text, spans, own): Wording, style: &BoxStyle, rect: SlideRect) -> (Block, bool, f32) {
    let width = columns::width_of(style, rect.w);
    let high = columns::height_of(style, rect.h);
    let too_big = |block: &Block| block.height > high || block.width > width + 0.5;
    let lines = Lines::new(fonts, (text, spans, own), style);
    let lay_out = |fonts: &mut Fonts, size: f32| {
        let block = lines.lay_out(fonts, (text, spans), style, size, Some(width));
        let gap = if own.is_empty() { spacing_at(style, size) } else { 0.0 };
        columns::share_out(block, text, gap, style, rect)
    };
    let (shrinks, grows) = match style.scaling {
        Scaling::None => (false, false),
        Scaling::TextDown => (true, false),
        Scaling::TextUp => (false, true),
        Scaling::TextUpOrDown => (true, true),
        // The box is fitted to the text before it gets here.
        Scaling::ContainerUpOrDown => (false, false),
    };
    // Fitted before (the same slide drawn again): laid out once, at the size it came to.
    let box_size = (rect.w, rect.h);
    if let Some(size) = fonts.fitted_size((text, spans, own), style, box_size) {
        let block = lay_out(fonts, size);
        let overflow = too_big(&block);
        return (block, overflow, size);
    }
    let floor = style.min_size.min(style.size).max(1.0);
    // (What the last column has no room for would run off the slide: they go smaller than others.)
    let floor = if style.columns.is_some() { floor.min(style.size / 2.0).max(1.0) } else { floor };
    let mut size = style.size.max(floor);
    let mut block = lay_out(fonts, size);
    // A written line a little too long for the box is made a little smaller, so it stays on one
    // row, as lyrics are written; one much too long (a paragraph, a Bible verse) wraps instead.
    if shrinks && style.columns.is_none() && wraps(&block.layout, text) {
        let lowest = (style.size * KEEP_LINES_DOWN_TO).max(floor);
        let mut trial = size;
        while trial > lowest {
            trial = (trial * SHRINK_STEP).max(lowest);
            let smaller = lay_out(fonts, trial);
            if !wraps(&smaller.layout, text) {
                (size, block) = (trial, smaller);
                break;
            }
        }
    }
    if too_big(&block) {
        while shrinks && too_big(&block) && size > floor {
            size = (size * SHRINK_STEP).max(floor);
            block = lay_out(fonts, size);
        }
    } else if grows && !text.trim().is_empty() {
        // Grow in small steps and keep the last size that still fitted.
        while size < LARGEST_GROWN {
            let bigger = lay_out(fonts, size * 1.04);
            if too_big(&bigger) {
                break;
            }
            size *= 1.04;
            block = bigger;
        }
    }
    let overflow = too_big(&block);
    fonts.remember_fit((text, spans, own), style, box_size, size);
    (block, overflow, size)
}

/// Each step words are made smaller by until they fit their box: those that would fit at a size are
/// drawn at more than this share of it.
pub const SHRINK_STEP: f32 = 0.96;

/// How far below its size text is made smaller to keep each written line on one row, before
/// it is left to wrap.
const KEEP_LINES_DOWN_TO: f32 = 0.7;

/// Whether a written line of the text runs onto more than one row.
fn wraps(layout: &Layout<Ink>, text: &str) -> bool {
    layout.len() > text.split('\n').count()
}

/// The paragraph spacing at a size: set at the box's font size, kept in proportion when the
/// text is shrunk or grown to fit.
fn spacing_at(style: &BoxStyle, size: f32) -> f32 {
    style.paragraph_spacing.max(0.0) * size / style.size.max(1.0)
}

/// How much paragraph spacing adds to the text's height: one gap for each line break.
fn gaps_total(text: &str, style: &BoxStyle, size: f32) -> f32 {
    spacing_at(style, size) * text.trim_end().matches('\n').count() as f32
}

/// Which paragraph a line of the layout starts in (0 for the first): the line breaks before it.
fn paragraph_of(text: &str, line_start: usize) -> usize {
    text.get(..line_start).map_or(0, |before| before.matches('\n').count())
}

/// Text made bigger to fill its box stops growing here, in slide units.
const LARGEST_GROWN: f32 = 1200.0;

fn color(c: Rgba) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a)
}

fn shadow_alpha(look: Shadow) -> f32 {
    f32::from(look.color.a) / 255.0 * look.opacity.clamp(0.0, 1.0)
}

fn shadow_offset(look: Shadow) -> Affine {
    let fall = f64::from(look.angle).to_radians();
    let offset = f64::from(look.offset);
    // The angle is counted anticlockwise, and the slide's y runs downwards.
    Affine::translate((offset * fall.cos(), -offset * fall.sin()))
}

fn shadow_layer_count(alpha: f32, cap: usize) -> usize {
    ((255.0 * alpha).ceil() as usize).clamp(1, cap)
}

/// Outermost first. Sample the Gaussian at equal steps of composited alpha, placing each
/// stroke halfway between the two levels it separates. Cut off at the same 2.5 sigma as Vello.
fn shadow_layers(std_dev: f64, alpha: f32, group_alpha: f32, count: usize) -> impl Iterator<Item = (f64, f32)> {
    let tail = (-0.5_f64 * 2.5 * 2.5).exp();
    let mut coverage = 0.0;
    (1..=count).map(move |step| {
        // The first, faintest layer reaches furthest out: its level sits at the tail.
        let weight = (step as f64 - 0.5) / count as f64;
        let radius = std_dev * (-2.0 * (tail + (1.0 - tail) * weight).ln()).sqrt();
        let level = (f64::from(alpha) * 255.0 * step as f64 / count as f64).round();
        let target = level / (255.0 * f64::from(group_alpha));
        // Vello packs the brush into 8 bits. Carry the actual accumulated alpha forward so
        // quantising one brush does not move all the following levels off target.
        let brush = if coverage < 1.0 {
            (255.0 * (target - coverage) / (1.0 - coverage)).round().clamp(0.0, 255.0) / 255.0
        } else {
            0.0
        };
        coverage += (1.0 - coverage) * brush;
        (2.0 * radius, brush as f32)
    })
}

/// The passes the shadow of a box's words is drawn in, the widest first: each with how dark it is.
fn shadow_strokes(style: &BoxStyle) -> Vec<(Stroke, f32)> {
    let look = style.shadow_look;
    let alpha = shadow_alpha(look);
    if !style.shadow || alpha <= 0.0 {
        return Vec::new();
    }
    let std_dev = f64::from(look.blur.max(0.0)) / 2.0;
    // Each pass repeats the glyph outlines. Keep the text cap lower than the shape cap
    // so that a slide with many words has a bounded cost per glyph run.
    // Words keep the six passes their shadow has always cost (it is on most slides); only how
    // wide each is and how dark changes, so the six fade evenly.
    let count = if std_dev > 0.0 { shadow_layer_count(alpha, 6) } else { 1 };
    shadow_layers(std_dev, alpha, 1.0, count)
        .map(|(width, alpha)| (Stroke::new(f64::from(style.outline_width) * 2.0 + width).with_join(Join::Round), alpha))
        .collect()
}

/// Draws one box: soft shadow, then outline, then fill. Returns whether the text overflowed,
/// and where the words it drew lie: `None` when it drew none (no words, or none of their
/// paragraphs shown yet), or when they scroll and so lie nowhere for long.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_text_box(
    scene: &mut Scene,
    fonts: &mut Fonts,
    to_target: Affine,
    words: Wording,
    style: &BoxStyle,
    rect: SlideRect,
    time: f32,
    paragraphs: Option<&[f32]>,
) -> (bool, Option<Laid>) {
    text_box(Some(scene), fonts, to_target, words, style, rect, time, paragraphs)
}

/// Whether a box's words would overflow, and where they would lie, if it were drawn in `rect`,
/// drawing nothing: the same fitting and placing as [`draw_text_box`], which it is.
fn measure_text_box(
    fonts: &mut Fonts,
    words: Wording,
    style: &BoxStyle,
    rect: SlideRect,
    time: f32,
    paragraphs: Option<&[f32]>,
) -> (bool, Option<Laid>) {
    text_box(None, fonts, Affine::IDENTITY, words, style, rect, time, paragraphs)
}

/// A box's words fitted to their box and placed in it: what [`text_box`] draws, and what a caret
/// typed among them is placed by ([`crate::edit`]), so the two can never differ.
pub(crate) struct Placed {
    /// The words as they are drawn (lines changed, list marks put in, caps).
    pub text: String,
    pub layout: Layout<Ink>,
    /// The marks before lines that have looks of their own.
    marks: Vec<Mark>,
    pub overflow: bool,
    /// The size the words came to.
    pub size: f32,
    /// The box inside its margins.
    pub rect: SlideRect,
    /// Where the layout's own corner lies on the slide.
    pub left: f64,
    pub top: f64,
    /// The paragraph spacing at that size: each line lies lower by one for each line break
    /// above it. Lines with looks of their own have theirs in the layout already.
    pub spacing: f64,
    /// The height of the words, their paragraph spacing with them (of the highest column).
    pub block_height: f32,
    /// The columns the words are in, or none.
    pub columns: Vec<columns::Column>,
}

impl Placed {
    /// How much lower than the layout says a line starting at `line_start` lies.
    pub fn gap_before(&self, line_start: usize) -> f64 {
        let up = columns::column_of(&self.columns, line_start).up;
        self.spacing * paragraph_of(&self.text, line_start) as f64 - f64::from(up)
    }

    /// How far right of where the layout says it lies.
    pub fn across(&self, line_start: usize) -> f64 {
        f64::from(columns::column_of(&self.columns, line_start).across)
    }
}

/// Fits a box's words to `rect` and places them in it, `time` seconds after they were put on.
pub(crate) fn place_text(fonts: &mut Fonts, words: Wording, style: &BoxStyle, rect: SlideRect, time: f32) -> Placed {
    // Text moving sideways runs on one long line.
    let own = sp_model::paragraphs::drawn(words.2, words.0, style);
    let look = sp_model::paragraphs::look_of_words(own, style);
    let drawn = look.drawn(words.0, words.1, style.scroll.sideways());
    let (text, spans) = (&*drawn.text, &*drawn.spans);
    // The text is laid out inside the box's margins.
    let [left, top, right, bottom] = style.margins.map(|margin| margin.max(0.0));
    let rect = SlideRect {
        x: rect.x + left,
        y: rect.y + top,
        w: (rect.w - left - right).max(1.0),
        h: (rect.h - top - bottom).max(1.0),
    };
    // Scrolling text keeps its size: it moves instead of being made to fit.
    let scroll = style.scroll;
    let (block, overflow, size) = match scroll {
        sp_model::Scroll::None => fit(fonts, (text, spans, own), style, rect),
        way => {
            let width = (!way.sideways()).then_some(rect.w);
            let lines = Lines::new(fonts, (text, spans, own), style);
            (lines.lay_out(fonts, (text, spans), style, style.size, width), false, style.size)
        }
    };
    let Block { layout, height: block_height, marks, columns, .. } = block;
    // Paragraph spacing moves each line down by a gap for each line break above it.
    let spacing = if own.is_empty() { f64::from(spacing_at(style, size)) } else { 0.0 };
    // Place the text block in its box (in the middle it may spill both ways when it overflows).
    let spare = f64::from(rect.h) - f64::from(block_height);
    let mut left = f64::from(rect.x);
    let mut top = f64::from(rect.y)
        + match style.valign {
            VAlign::Top => 0.0,
            VAlign::Middle => spare / 2.0,
            VAlign::Bottom => spare,
        };
    if scroll.sideways() {
        left += f64::from(scrolled(scroll, time, rect.w, layout.width()));
    } else if scroll != sp_model::Scroll::None {
        top = f64::from(rect.y) + f64::from(scrolled(scroll, time, rect.h, block_height));
    }
    // The baseline raises (or lowers) the whole block, in proportion to the size it is drawn at.
    top -= f64::from(style.baseline * size / style.size.max(1.0));
    let text = drawn.text.into_owned();
    Placed { text, layout, marks, overflow, size, rect, left, top, spacing, block_height, columns }
}

/// Whether any of a slide's words don't fit their box, as [`Built::overflow`] says of it drawn
/// with the theme, drawing nothing: no picture, video or web page of the slide is asked for.
pub fn words_overflow(fonts: &mut Fonts, slide: &Slide, theme: &Theme) -> bool {
    measure_words(fonts, slide, theme, &mut |_, words| words.overflow)
}

/// The words of one box of a slide as they are drawn ([`measure_words`]).
pub struct MeasuredWords<'a> {
    pub object: &'a Object,
    /// The look they have in the slide's template.
    pub look: &'a BoxStyle,
    /// The box as it is drawn.
    pub rect: SlideRect,
    /// The size they come to in it, in slide units.
    pub size: f32,
    /// They don't fit it all the same.
    pub overflow: bool,
}

/// Fits the words of each box that is shown to it, as they are drawn, and hands them to `each` until
/// that says true, which is then what this says. Draws nothing: no picture, video or web page of
/// the slide is asked for.
pub fn measure_words(
    fonts: &mut Fonts,
    slide: &Slide,
    theme: &Theme,
    each: &mut dyn FnMut(&mut Fonts, MeasuredWords) -> bool,
) -> bool {
    let Some(template) = theme.template_for(slide) else { return false };
    let shown = template.shown(slide);
    let slide: &Slide = &shown;
    if slide.words_hidden {
        return false;
    }
    let plan = slide.end_mark.map(|floor| end_mark_plan(fonts, slide, template, &theme.end_look, floor, 0.0));
    slide.objects.iter().enumerate().filter(|(_, object)| !object.hidden).any(|(at, object)| {
        let ObjectKind::Text { text, style, spans, .. } = &object.kind else { return false };
        let look = if object.is_linked_text() {
            template.object_text_base(object).map(|base| style.over(&base))
        } else {
            template.text_style(object.role.as_ref(), style)
        };
        let Some(look) = look else { return false };
        // Bent along lines, they fill their box whatever their size.
        if bent::wanted(object.words_along.as_ref(), text, &look).is_some() {
            return false;
        }
        let rect = object.frame.unwrap_or_else(|| template.place_for(object.role.as_ref()));
        let rect = if look.scaling == Scaling::ContainerUpOrDown {
            fitted_container(fonts, (text, spans, object.paragraphs()), &look, rect)
        } else {
            rect
        };
        let rect = match plan.as_ref().and_then(|plan| plan.cut_for(at)) {
            Some(cut) => SlideRect { h: (rect.h - cut).max(1.0), ..rect },
            None => rect,
        };
        let Placed { size, overflow, .. } = place_text(fonts, (text, spans, object.paragraphs()), &look, rect, 0.0);
        each(fonts, MeasuredWords { object, look: &look, rect, size, overflow })
    })
}

/// Whether measured words would fit their box at this size, a line too long for it wrapped onto more
/// rows. Drawn smaller than that, they were made so to keep each line on one row ([`fit`]).
pub fn words_fit_at(fonts: &mut Fonts, words: &MeasuredWords, size: f32) -> bool {
    let ObjectKind::Text { text, spans, .. } = &words.object.kind else { return true };
    let share = size / words.look.size.max(1.0);
    let mut spans = spans.clone();
    spans.iter_mut().filter_map(|span| span.style.size.as_mut()).for_each(|own| *own *= share);
    let mut lines = words.object.paragraphs().to_vec();
    sp_model::paragraphs::scale(&mut lines, share);
    let style = BoxStyle {
        size,
        letter_spacing: words.look.letter_spacing * share,
        paragraph_spacing: words.look.paragraph_spacing * share,
        scaling: Scaling::None,
        ..words.look.clone()
    };
    !place_text(fonts, (text, &spans, &lines), &style, words.rect, 0.0).overflow
}

/// How many times as large measured words could be, bent by these lines, for the longest to end with its
/// line (1 where they fill a room). `None` if they can't be bent: they are too many, or one of their
/// letters has no outline. They are drawn straight then.
pub fn words_bend(fonts: &mut Fonts, words: &MeasuredWords, along: &sp_model::Outline) -> Option<f64> {
    let ObjectKind::Text { text, spans, .. } = &words.object.kind else { return None };
    let along = bent::wanted(Some(along), text, words.look)?;
    let shown = (text.as_str(), spans.as_slice(), words.object.paragraphs());
    Some(bent::bent(fonts, shown, words.look, (words.rect.w, words.rect.h), along)?.largest)
}

/// How wide the longest line of measured words is, on one row at the size the box gives them.
pub fn longest_line(fonts: &mut Fonts, words: &MeasuredWords) -> f32 {
    let ObjectKind::Text { text, spans, .. } = &words.object.kind else { return 0.0 };
    let own = sp_model::paragraphs::drawn(words.object.paragraphs(), text, words.look);
    let look = sp_model::paragraphs::look_of_words(own, words.look);
    let drawn = look.drawn(text, spans, false);
    let lines = Lines::new(fonts, (&drawn.text, &drawn.spans, own), words.look);
    lines.lay_out(fonts, (&drawn.text, &drawn.spans), words.look, words.look.size, None).width
}

/// How high the small letters of a box's font are (its x, or its X where the box draws capitals
/// only), as a share of the size: measured on one drawn, in the font found here for the box's
/// words, as what a font says of itself can be wrong. `None` when none can be drawn. Reads the
/// font's file: not for the screens' thread.
pub fn small_letter(fonts: &mut Fonts, style: &BoxStyle) -> Option<f32> {
    if let Some(height) = fonts.letter_height(style) {
        return height;
    }
    let height = draw_small_letter(fonts, style);
    fonts.remember_letter(style, height);
    height
}

fn draw_small_letter(fonts: &mut Fonts, style: &BoxStyle) -> Option<f32> {
    // The picture ends at the letter's baseline, with room on both sides.
    const SIZE: u32 = 200;
    let size = SIZE as f32;
    let letter = if style.caps == sp_model::Caps::AllCaps { "X" } else { "x" };
    let layout = lay_out_within(fonts, letter, &[], style, size, None);
    let line = layout.lines().next()?;
    let run = line.items().find_map(|item| match item {
        PositionedLayoutItem::GlyphRun(run) => Some(run),
        _ => None,
    })?;
    let coords: Vec<i16> = run.run().normalized_coords().iter().map(|c| c.to_bits()).collect();
    let drawn = run.positioned_glyphs().next().map(|g| Glyph { id: g.id, x: size / 2.0, y: size })?;
    let mut scene = Scene::new();
    scene
        .draw_glyphs(run.run().font())
        .font_size(size)
        .normalized_coords(&coords)
        .brush(Color::WHITE)
        .draw(Fill::NonZero, std::iter::once(drawn));
    let mut painter = crate::ProcessorPainter::new();
    let pixels = painter.paint(&scene, SIZE * 2, SIZE, false, &[]).ok()?;
    // Its topmost row is covered in part.
    let (rows, _) = pixels.as_chunks::<{ SIZE as usize * 2 * 4 }>();
    let covered = rows.iter().map(|row| row.iter().step_by(4).copied().max().unwrap_or(0));
    let (above, top) = covered.enumerate().find(|(_, covered)| *covered > 0)?;
    Some((size - 1.0 - above as f32 + f32::from(top) / 255.0) / size)
}

/// The words of one text object of a slide, fitted and placed as [`draw_objects`] draws them:
/// in the slide's template, without the words the template has no box for, in the box fitted to
/// its text when it is set so, and in the shorter box that makes room for the end of a song's
/// mark. With them, the look they are drawn in, the box, and the object as it is shown. `None`
/// for an object that isn't there, isn't text, or has no look in the template.
pub(crate) fn place_object_words(
    fonts: &mut Fonts,
    slide: &Slide,
    theme: &Theme,
    id: sp_model::Uuid,
    time: f32,
) -> Option<(Placed, BoxStyle, SlideRect, Object)> {
    let template = theme.template_for(slide)?;
    let shown = template.shown(slide);
    let slide: &Slide = &shown;
    let (at, object) = slide.objects.iter().enumerate().find(|(_, object)| object.id == id)?;
    let ObjectKind::Text { text, style, spans, .. } = &object.kind else { return None };
    let look = template.text_style(object.role.as_ref(), style)?;
    let rect = object.frame.unwrap_or_else(|| template.place_for(object.role.as_ref()));
    let rect = if look.scaling == Scaling::ContainerUpOrDown {
        fitted_container(fonts, (text, spans, object.paragraphs()), &look, rect)
    } else {
        rect
    };
    let plan = match slide.end_mark {
        Some(floor) if !slide.words_hidden => Some(end_mark_plan(fonts, slide, template, &theme.end_look, floor, time)),
        _ => None,
    };
    let words_rect = match plan.as_ref().and_then(|plan| plan.cut_for(at)) {
        Some(cut) => SlideRect { h: (rect.h - cut).max(1.0), ..rect },
        None => rect,
    };
    let placed = place_text(fonts, (text, spans, object.paragraphs()), &look, words_rect, time);
    Some((placed, look, rect, object.clone()))
}

/// [`draw_text_box`], or with no scene only its fitting and placing ([`measure_text_box`]).
#[allow(clippy::too_many_arguments)]
fn text_box(
    scene: Option<&mut Scene>,
    fonts: &mut Fonts,
    to_target: Affine,
    words: Wording,
    style: &BoxStyle,
    rect: SlideRect,
    time: f32,
    paragraphs: Option<&[f32]>,
) -> (bool, Option<Laid>) {
    let placed = place_text(fonts, words, style, rect, time);
    let Placed { ref text, ref layout, ref marks, overflow, size, rect, left, top, block_height, .. } = placed;
    let scroll = style.scroll;
    let text = text.as_str();
    let gap_before = |line_start: usize| placed.gap_before(line_start);
    // Of paragraphs that come one by one only those that have come show, each in its place.
    let own = sp_model::paragraphs::drawn(words.2, words.0, style);
    let reached = |line| sp_model::paragraphs::is_shown(paragraphs, sp_model::paragraphs::paragraph_of(own, line));
    let shows = |line_start: usize| paragraphs.is_none() || reached(paragraph_of(text, line_start));
    // Where the words lie: from the first line shown to the last, each with the gaps above it.
    let mut laid: Option<Laid> = None;
    if scroll == sp_model::Scroll::None && !text.trim().is_empty() {
        for line in layout.lines().filter(|line| shows(line.text_range().start)) {
            let (metrics, gap) = (line.metrics(), gap_before(line.text_range().start));
            let line_top = (top + f64::from(metrics.block_min_coord) + gap) as f32;
            let bottom = (top + f64::from(metrics.block_max_coord) + gap) as f32;
            let (top, bottom) = laid.map_or((line_top, bottom), |above| (above.top, above.bottom.max(bottom)));
            // The line's reach across: from where it starts to where its last letter ends (a
            // justified line, spread over the box, its whole width).
            let (start, end) = if style.align == Align::Justify {
                (metrics.inline_min_coord, metrics.inline_max_coord)
            } else {
                let start = metrics.inline_min_coord + metrics.offset;
                (start, start + metrics.advance)
            };
            let left = left + placed.across(line.text_range().start);
            let (start, end) = ((left + f64::from(start)) as f32, (left + f64::from(end)) as f32);
            let (start, end) = laid.map_or((start, end), |above| (above.left.min(start), above.right.max(end)));
            laid = Some(Laid { size, centre: rect.x + rect.w / 2.0, top, bottom, left: start, right: end });
        }
    }
    // Only measured: where the words lie is all that was asked.
    let Some(scene) = scene else { return (overflow, laid) };
    // Scrolling text shows only inside its box.
    let clipped = scroll != sp_model::Scroll::None;
    if clipped {
        let (x, y) = (f64::from(rect.x), f64::from(rect.y));
        scene.push_clip_layer(Fill::NonZero, to_target, &Rect::new(x, y, x + f64::from(rect.w), y + f64::from(rect.h)));
    }
    let origin = to_target * Affine::translate((left, top));
    let outline_width = f64::from(style.outline_width);
    let outline = Stroke::new(outline_width * 2.0).with_join(Join::Round);
    // The text's colour, or a gradient over the whole block of text.
    let block = Rect::new(0.0, 0.0, f64::from(rect.w), f64::from(block_height));
    let fill: vello::peniko::Brush = if style.gradient.on() {
        gradients::brush(&style.gradient, style.fill, block)
    } else {
        color(style.fill).into()
    };
    let outline_color = color(style.outline_color);
    let shadow_ink = color(Rgba { a: 255, ..style.shadow_look.color });
    let shadow_place = shadow_offset(style.shadow_look);
    let layers = shadow_strokes(style);

    // A band of colour behind each line: under its words, or across the box.
    if style.line_fill.on {
        let pad_x = f64::from(style.size) * 0.2;
        let pad_y = f64::from(style.size) * 0.06;
        let corner = f64::from(style.size) * 0.12;
        for line in layout.lines() {
            let m = line.metrics();
            if m.advance - m.hanging_advance <= 0.0 || !shows(line.text_range().start) {
                continue;
            }
            let start = line.text_range().start;
            let origin = origin * Affine::translate((placed.across(start), gap_before(start)));
            let (left, right) = if style.line_fill.full_width {
                (0.0, f64::from(columns::width_of(style, rect.w)))
            } else {
                let start = m.inline_min_coord + m.offset;
                (f64::from(start) - pad_x, f64::from(start + m.advance - m.hanging_advance) + pad_x)
            };
            let band = RoundedRect::new(
                left,
                f64::from(m.content_block_min_coord) - pad_y,
                right,
                f64::from(m.content_block_max_coord) + pad_y,
                if style.line_fill.full_width { 0.0 } else { corner },
            );
            scene.fill(Fill::NonZero, origin, color(style.line_fill.color), None, &band);
        }
    }

    // Each line of the words and how far it is moved from its place in the layout; then the marks.
    let mut drawn: Vec<_> = Vec::with_capacity(layout.len() + marks.len());
    for line in layout.lines() {
        let start = line.text_range().start;
        if shows(start) {
            drawn.push((line, (placed.across(start), gap_before(start))));
        }
    }
    for mark in marks.iter().filter(|mark| reached(mark.line)) {
        if let Some((picture, [wide, high])) = &mark.picture {
            let rect = SlideRect { x: mark.x, y: mark.baseline - high, w: *wide, h: *high };
            let outline = Rect::new(rect.x.into(), rect.y.into(), (rect.x + rect.w).into(), (rect.y + rect.h).into());
            paint_picture(scene, origin, picture, ImageFit::Stretch, rect, &outline.to_path(0.1));
        } else if let Some(line) = mark.layout.get(0) {
            let down = mark.baseline - line.metrics().baseline;
            drawn.push((line, (f64::from(mark.x), f64::from(down))));
        }
    }
    if word_looks::any_highlight(layout) {
        for (line, place) in &drawn {
            word_looks::draw_highlights(scene, origin * Affine::translate(*place), line);
        }
    }

    for pass in [Pass::Shadow, Pass::Outline, Pass::Fill] {
        if (pass == Pass::Shadow && layers.is_empty()) || (pass == Pass::Outline && outline_width <= 0.0) {
            continue;
        }
        for (line, (aside, down)) in &drawn {
            let origin = origin * Affine::translate((*aside, *down));
            // The gradient stays put over the whole block, whichever line it is drawn on.
            let brush_place = Some(Affine::translate((-aside, -down)));
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(run) = item else {
                    continue;
                };
                let font = run.run().font();
                let size = run.run().font_size();
                // A span's own colour is a flat one, over any gradient the box has.
                let own_ink: Option<vello::peniko::Brush> = run.style().brush.fill.map(|ink| color(ink).into());
                let run_fill = own_ink.as_ref().unwrap_or(&fill);
                let coords: Vec<i16> = run.run().normalized_coords().iter().map(|c| c.to_bits()).collect();
                let glyphs: Vec<Glyph> = run.positioned_glyphs().map(|g| Glyph { id: g.id, x: g.x, y: g.y }).collect();
                match pass {
                    Pass::Shadow => {
                        let shadow = origin * shadow_place;
                        for (stroke, alpha) in &layers {
                            let glyphs_for_shadow = scene
                                .draw_glyphs(font)
                                .font_size(size)
                                .transform(shadow)
                                .normalized_coords(&coords)
                                .brush(shadow_ink)
                                .brush_alpha(*alpha);
                            if stroke.width > 0.0 {
                                glyphs_for_shadow.draw(stroke, glyphs.iter().copied());
                            } else {
                                glyphs_for_shadow.draw(Fill::NonZero, glyphs.iter().copied());
                            }
                        }
                    }
                    Pass::Outline => scene
                        .draw_glyphs(font)
                        .font_size(size)
                        .transform(origin)
                        .normalized_coords(&coords)
                        .brush(outline_color)
                        .draw(&outline, glyphs.iter().copied()),
                    Pass::Fill => scene
                        .draw_glyphs(font)
                        .font_size(size)
                        .transform(origin)
                        .brush_transform(brush_place)
                        .normalized_coords(&coords)
                        .brush(run_fill)
                        .draw(Fill::NonZero, glyphs.iter().copied()),
                }
                // Underline and strike-through are bars across the run, in the text's colour.
                if pass == Pass::Fill {
                    let metrics = run.run().font_metrics();
                    let (left, baseline) = (f64::from(run.offset()), f64::from(run.baseline()));
                    let right = left + f64::from(run.advance());
                    let bars = [
                        (run.style().underline.is_some(), metrics.underline_offset, metrics.underline_size),
                        (run.style().strikethrough.is_some(), metrics.strikethrough_offset, metrics.strikethrough_size),
                    ];
                    for (wanted, offset, thickness) in bars {
                        if wanted {
                            let y = baseline - f64::from(offset);
                            let bar = Rect::new(left, y, right, y + f64::from(thickness.max(1.0)));
                            scene.fill(Fill::NonZero, origin, run_fill, brush_place, &bar);
                        }
                    }
                }
            }
        }
    }
    if clipped {
        scene.pop_layer();
    }
    (overflow, laid)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    Shadow,
    Outline,
    Fill,
}

#[cfg(test)]
mod own_lines;

#[cfg(test)]
mod tests {
    use sp_model::parse_song_text;

    use super::*;

    /// Words by themselves, with no outline, box or picture, are something drawn; no slide is not.
    #[test]
    fn a_slide_of_plain_words_draws_something_and_no_slide_draws_nothing() {
        let theme = Theme::builtin();
        let mut fonts = Fonts::bundled_only();
        let words = Slide::new(vec![sp_model::Object::text(sp_model::Role::primary(), "Morning light")]);
        let mut over = |slide| {
            let layers = Layers { slide, ..Default::default() };
            build_layer_parts(&mut fonts, &layers, &theme, 640, 360).over
        };
        let drawn = over(Some(&words));
        assert!(drawn.encoding().is_empty(), "the words come with a shape: this test shows nothing");
        assert!(!draws_nothing(&drawn));
        assert!(draws_nothing(&over(None)));
    }

    /// What is measured without drawing is what the drawing says, for words that fit and words
    /// that don't, in every template of the built-in theme.
    #[test]
    fn words_that_do_not_fit_are_told_without_drawing_as_the_drawing_tells_them() {
        let theme = Theme::builtin();
        let mut fonts = Fonts::bundled_only();
        let long = "Amazing grace how sweet the sound that saved a wretch like me\n".repeat(40);
        let mut told = Vec::new();
        for words in ["Amazing grace", long.trim_end()] {
            let song = parse_song_text("Harbour", &format!("[Verse]\n{words}"));
            let slide = song.slides().next().expect("a slide").1;
            for template in theme.templates.iter().map(|template| Some(template.id)).chain([None]) {
                for end_mark in [None, Some(1.0)] {
                    let slide = Slide { template, end_mark, ..slide.clone() };
                    let drawn = build_scene(&mut fonts, Some(&slide), &theme, 1920, 1080).overflow;
                    assert_eq!(words_overflow(&mut fonts, &slide, &theme), drawn, "{template:?} {end_mark:?}");
                    told.push(drawn);
                }
            }
            let hidden = Slide { words_hidden: true, ..slide.clone() };
            assert!(!words_overflow(&mut fonts, &hidden, &theme), "words not shown spill nothing");
        }
        assert!(told.contains(&true) && told.contains(&false), "both were tried: {told:?}");
    }

    /// The size said of each box's words is the one they are drawn at, in one language and in two.
    #[test]
    fn the_size_measured_is_the_size_drawn() {
        let theme = Theme::builtin();
        let mut fonts = Fonts::bundled_only();
        let (few, many) = ("Amazing grace", "Amazing grace how sweet the sound\n".repeat(8));
        let mut shrunk = 0;
        for (first, second) in [(few, None), (many.trim_end(), None), (few, Some(many.trim_end()))] {
            let slide = slide(first, second);
            let mut sizes = Vec::new();
            let stopped = measure_words(&mut fonts, &slide, &theme, &mut |_, words| {
                shrunk += usize::from(words.size < words.look.size);
                sizes.push((words.object.id, words.size, words.overflow));
                false
            });
            assert!(!stopped);
            assert_eq!(sizes.len(), 1 + usize::from(second.is_some()));
            for (id, size, overflow) in sizes {
                let (placed, ..) =
                    place_object_words(&mut Fonts::bundled_only(), &slide, &theme, id, 0.0).expect("words");
                assert_eq!((size, overflow), (placed.size, placed.overflow));
            }
        }
        assert_eq!(shrunk, 2);
    }

    /// The slides' own face draws an x 0.432 of its size high in every cut, though its Regular
    /// says 0.460 of itself.
    #[test]
    fn a_fonts_small_letters_are_as_high_as_they_are_drawn() {
        let mut fonts = Fonts::bundled_only();
        let style = Theme::builtin().templates[0].boxes[0].clone();
        for weight in [400, 700] {
            for italic in [false, true] {
                for size in [12.0, 96.0] {
                    let style = BoxStyle { weight, italic, size, ..style.clone() };
                    let height = small_letter(&mut fonts, &style).expect("drawn");
                    assert!((height - 0.432).abs() < 0.004, "{weight} {italic} {size}: {height}");
                }
            }
        }
    }

    /// A box that draws capitals only has no letter smaller than those.
    #[test]
    fn the_small_letters_of_a_box_in_capitals_are_its_capitals() {
        let mut fonts = Fonts::bundled_only();
        let style = Theme::builtin().templates[0].boxes[0].clone();
        let mut height = |caps| small_letter(&mut fonts, &BoxStyle { caps, ..style.clone() }).expect("drawn");
        let small = height(sp_model::Caps::None);
        assert!(height(sp_model::Caps::AllCaps) > small * 1.3);
        for with_small in [sp_model::Caps::Lowercase, sp_model::Caps::TitleCase, sp_model::Caps::StartCase] {
            assert_eq!(height(with_small), small, "{with_small:?}");
        }
    }

    /// In two languages, the words of either are enough for them not to fit.
    #[test]
    fn a_translation_that_does_not_fit_is_told_as_the_words_are() {
        let theme = Theme::builtin();
        let mut fonts = Fonts::bundled_only();
        let long = "О, благодать, спасён тобой я из пучины бед\n".repeat(40);
        for (first, second, spills) in [
            ("Amazing grace", "О, благодать", false),
            ("Amazing grace", long.trim_end(), true),
            (long.trim_end(), "О, благодать", true),
        ] {
            let slide = slide(first, Some(second));
            let drawn = build_scene(&mut fonts, Some(&slide), &theme, 1920, 1080).overflow;
            assert_eq!((words_overflow(&mut fonts, &slide, &theme), drawn), (spills, spills));
        }
    }

    /// Media that fills the slide is all that is seen of the lower part whatever the slide
    /// has under it, and where the slide is not the whole screen only on a black Backdrop;
    /// media fitted inside the slide only on black, with no picture; never an NDI picture.
    /// The same is said of media that is not there yet, whatever the theme's own picture or
    /// the NDI picture, which it would take the place of.
    #[test]
    fn media_is_all_of_the_lower_part_where_it_hides_the_rest_or_the_rest_is_black() {
        let black = Rgba { r: 0, g: 0, b: 0, a: 255 };
        let red = Rgba { r: 200, ..black };
        let none = UnderOf {
            size: (1920, 1080),
            backdrop: None,
            backdrop_picture: None,
            colour: None,
            ndi: None,
            media: None,
            theme_picture: None,
            waiting: None,
            placement: Placement::default(),
        };
        assert_eq!(none.media_alone(), None, "no media");
        assert!(none.alone_under(ImageFit::Fit) && none.alone_under(ImageFit::Fill));
        let themed = UnderOf { theme_picture: Some("picture".to_owned()), ..none.clone() };
        assert!(themed.alone_under(ImageFit::Fit), "media takes the theme picture's place");
        for fit in [ImageFit::Fill, ImageFit::Fit, ImageFit::Stretch] {
            let hides = fit != ImageFit::Fit;
            let plain = UnderOf { media: Some((7, fit)), backdrop: Some(black), ..none.clone() };
            assert_eq!(plain.media_alone(), Some(fit));
            for (other, alone) in [
                (UnderOf { colour: Some(red), ..plain.clone() }, hides),
                (UnderOf { backdrop: Some(red), ..plain.clone() }, hides),
                (UnderOf { backdrop_picture: Some((3, ImageFit::Fill)), ..plain.clone() }, hides),
                // A screen wider than the slide: the Backdrop's colour shows beside the slide.
                (UnderOf { backdrop: Some(red), size: (2560, 1080), ..plain.clone() }, false),
                (UnderOf { colour: Some(red), size: (2560, 1080), ..plain.clone() }, hides),
            ] {
                assert_eq!(other.media_alone(), alone.then_some(fit), "{other:?}");
                assert_eq!(other.alone_under(fit), alone, "{other:?}");
            }
            // An NDI picture as the media is not media alone; a video that starts takes its place.
            let camera = UnderOf { ndi: Some(("camera".to_owned(), fit)), ..plain.clone() };
            assert_eq!(camera.media_alone(), None);
            assert!(camera.alone_under(fit));
            // A see-through screen's clear backdrop is nothing drawn, wider than the slide or not.
            let clear = Rgba { r: 0, g: 0, b: 0, a: 0 };
            let see_through = UnderOf { backdrop: Some(clear), size: (2560, 1080), ..plain.clone() };
            assert_eq!(see_through.media_alone(), Some(fit));
        }
    }
    use sp_model::Role;

    /// A picture cut to a circle is cut to the circle as wide as its place's shorter side, in
    /// its middle, whatever the place's shape; one cut to rounded corners keeps its place, with
    /// a rounded rectangle's corner; one cut to nothing is its whole place.
    #[test]
    fn a_picture_is_cut_to_a_circle_in_the_middle_of_its_place_or_rounded_or_not_at_all() {
        use vello::kurbo::{Point, Shape as _};
        let wide = SlideRect { x: 100.0, y: 200.0, w: 400.0, h: 200.0 };
        let (bounds, radius) = picture_outline(ImageMask::Circle, None, wide);
        assert_eq!(bounds, Rect::new(200.0, 200.0, 400.0, 400.0));
        assert_eq!(radius, 100.0);
        let circle = box_path(bounds, radius);
        assert!(circle.contains(Point::new(300.0, 300.0)), "the middle shows");
        assert!(circle.contains(Point::new(300.0, 205.0)), "near the top of the circle shows");
        assert!(!circle.contains(Point::new(205.0, 205.0)), "its square's corner is cut away");
        assert!(!circle.contains(Point::new(150.0, 300.0)), "beside the circle is cut away");
        // Tall: the same circle, across the place's width.
        let tall = SlideRect { x: 0.0, y: 0.0, w: 100.0, h: 300.0 };
        assert_eq!(picture_outline(ImageMask::Circle, None, tall), (Rect::new(0.0, 100.0, 100.0, 200.0), 50.0));
        // Rounded: the usual corner unless one is set, a share of the shorter side.
        assert_eq!(picture_outline(ImageMask::Rounded, None, wide), (Rect::new(100.0, 200.0, 500.0, 400.0), 24.0));
        assert_eq!(picture_outline(ImageMask::Rounded, Some(0.5), wide).1, 100.0);
        let rounded = box_path(picture_outline(ImageMask::Rounded, Some(0.25), wide).0, 50.0);
        assert!(!rounded.contains(Point::new(102.0, 202.0)) && rounded.contains(Point::new(160.0, 202.0)));
        assert_eq!(picture_outline(ImageMask::None, Some(0.3), wide), (Rect::new(100.0, 200.0, 500.0, 400.0), 0.0));
    }

    /// The mask reaches the drawing: a picture cut to a circle is clipped (and filled) along
    /// the circle's curves; one cut to nothing along its place's straight sides.
    #[test]
    fn a_picture_cut_to_a_circle_is_drawn_along_the_circle() {
        use vello::low_level::vello_encoding::PathSegmentType;
        let curves = |mask: ImageMask| {
            let mut object = Object::image("circle-mask-test.png".to_owned(), "Face".to_owned(), 1, 1);
            object.frame = Some(SlideRect { x: 760.0, y: 340.0, w: 400.0, h: 400.0 });
            object.kind.set_image_mask(mask, None);
            let slide = Slide::new(vec![object]);
            let built = build_scene(&mut Fonts::bundled_only(), Some(&slide), &Theme::builtin(), 192, 108);
            let encoding = built.scene.encoding();
            assert!(encoding.n_clips >= 1, "{mask:?} is clipped to its outline");
            let tags = encoding.path_tags.iter().filter(|tag| tag.is_path_segment());
            tags.filter(|tag| tag.path_segment_type() == PathSegmentType::CUBIC_TO).count()
        };
        let (whole, circle) = (curves(ImageMask::None), curves(ImageMask::Circle));
        assert_eq!(whole, 0, "a picture's place is straight lines");
        assert!(circle >= 8, "the circle's fill and clip are curves: {circle}");
    }

    /// One cut to an outline shows only inside it, not in its holes, and casts its shadow, whatever
    /// its mask says; one whose outline fills nothing is shown whole.
    #[test]
    fn a_picture_is_cut_to_an_outline_of_its_own() {
        use OutlineStep::{Close, Line, Move};
        const RED: [u8; 3] = [230, 30, 30];
        const BLACK: [u8; 3] = [0, 0, 0];
        let file = "cut-to-an-outline-test.png";
        crate::show_picture(file, Picture::from_rgba(2, 2, [230, 30, 30, 255].repeat(4)).unwrap());
        // A triangle with a square hole.
        let steps = |fill| {
            let hole = [Move([0.1, 0.4]), Line([0.3, 0.4]), Line([0.3, 0.6]), Line([0.1, 0.6]), Close];
            let steps = [Move([0.0, 0.0]), Line([1.0, 0.5]), Line([0.0, 1.0]), Close].into_iter().chain(hole).collect();
            vec![OutlinePath { steps, fill, line: true }]
        };
        let picture = |object: &mut Object| {
            object.fill = None;
            object.kind = ObjectKind::image(file.to_owned(), None, ImageFit::Stretch);
            object.kind.set_image_mask(ImageMask::Circle, None);
        };
        let at = painted_outline(steps(PathFill::Own), picture);
        assert_eq!((at(110, 150), at(400, 300)), (RED, RED), "inside, where the circle would not reach");
        assert_eq!((at(690, 110), at(690, 490), at(220, 300)), (BLACK, BLACK, BLACK), "outside, and its hole");
        let cast = painted_outline(steps(PathFill::Own), |object| {
            picture(object);
            let color = Rgba::rgb(0, 0, 255);
            object.shadow = Some(sp_model::Shadow { color, opacity: 1.0, angle: 0.0, offset: 700.0, blur: 0.0 });
        });
        assert_eq!((cast(400, 300), cast(1100, 300)), (RED, [0, 0, 255]), "its shadow is as it is");
        assert_eq!((cast(1390, 110), cast(920, 300)), (BLACK, BLACK));
        let whole = painted_outline(steps(PathFill::None), |object| {
            picture(object);
            object.kind.set_image_mask(ImageMask::None, None);
        });
        assert_eq!((whole(690, 110), whole(220, 300)), (RED, RED));
        crate::forget_picture(file);
    }

    #[test]
    fn shadow_alpha_steps_use_the_available_layers() {
        for (cap, grouped, uncapped_alpha, capped_step) in [(24, true, 0.0681, 9), (16, false, 0.0341, 13)] {
            for (alpha, max_step) in [(uncapped_alpha, 1), (0.8, capped_step)] {
                let count = shadow_layer_count(alpha, cap);
                let group_alpha = if grouped { alpha } else { 1.0 };
                let mut coverage = 0.0;
                let mut previous = 0;
                let mut previous_width = 250.0;
                for (index, (width, brush)) in shadow_layers(50.0, alpha, group_alpha, count).enumerate() {
                    assert!(width > 0.0 && width < previous_width);
                    if grouped && index == count - 1 {
                        coverage = 1.0; // The shape's solid fill is its last layer.
                    } else {
                        coverage += (1.0 - coverage) * brush;
                    }
                    let level = (255.0 * coverage * group_alpha).round() as i32;
                    assert!((0..=max_step).contains(&(level - previous)), "{alpha}: {previous} to {level}");
                    previous = level;
                    previous_width = width;
                }
                assert_eq!(previous, (255.0 * alpha).round() as i32);
            }
        }
    }

    /// Two slides over the same video have the same lower part, so a fade between them may
    /// draw it once for both; anything that changes that part gives another answer.
    #[test]
    fn the_lower_part_is_the_same_for_two_slides_over_one_video_and_no_other() {
        let theme = Theme::builtin();
        let video = Picture::from_rgba(2, 2, vec![255; 16]).expect("picture");
        let other = Picture::from_rgba(2, 2, vec![255; 16]).expect("picture");
        let (first, second) = (slide("We lift our voices", None), slide("To the King of kings", None));
        fn of<'a>(media: Option<&'a Picture>, words: &'a Slide, change: &dyn Fn(&mut Layers<'a>)) -> Layers<'a> {
            let mut layers = Layers { media_fit: ImageFit::Fill, media, slide: Some(words), ..Layers::default() };
            change(&mut layers);
            layers
        }
        let same = |_: &mut Layers| {};
        let base = under_of(&of(Some(&video), &first, &same), &theme, 1920, 1080);
        assert_eq!(base, under_of(&of(Some(&video), &second, &same), &theme, 1920, 1080), "another slide");
        assert_eq!(base, under_of(&of(Some(&video), &first, &|l| l.time = 3.0), &theme, 1920, 1080));
        // Another picture (even one that looks the same), no picture, another fit, backdrop or size.
        assert_ne!(base, under_of(&of(Some(&other), &first, &same), &theme, 1920, 1080));
        assert_ne!(base, under_of(&of(None, &first, &same), &theme, 1920, 1080));
        assert_ne!(base, under_of(&of(Some(&video), &first, &|l| l.media_fit = ImageFit::Fit), &theme, 1920, 1080));
        let grey = Rgba { r: 9, g: 9, b: 9, a: 255 };
        assert_ne!(base, under_of(&of(Some(&video), &first, &|l| l.backdrop = Some(grey)), &theme, 1920, 1080));
        assert_ne!(base, under_of(&of(Some(&video), &first, &same), &theme, 1280, 720));
        assert_ne!(base, under_of(&of(Some(&video), &first, &|l| l.ndi_media = Some("cam")), &theme, 1920, 1080));
        // A theme with a background colour of its own draws it under the media.
        let mut coloured = Theme::builtin();
        coloured.background = Some(Rgba { r: 0, g: 0, b: 90, a: 255 });
        let with_colour = under_of(&of(Some(&video), &first, &same), &coloured, 1920, 1080);
        if themed_slide(&of(Some(&video), &first, &same), &coloured).is_some() {
            assert_ne!(base, with_colour);
        }
        // The theme's own picture counts only while there is no media.
        let mut pictured = Theme::builtin();
        pictured.background = None;
        pictured.background_picture = Some("hills.jpg".to_owned());
        let plain = Theme { background: None, ..Theme::builtin() };
        assert_eq!(
            under_of(&of(Some(&video), &first, &same), &pictured, 1920, 1080),
            under_of(&of(Some(&video), &first, &same), &plain, 1920, 1080)
        );
        if themed_slide(&of(None, &first, &same), &pictured).is_some() {
            assert_ne!(
                under_of(&of(None, &first, &same), &pictured, 1920, 1080),
                under_of(&of(None, &first, &same), &plain, 1920, 1080)
            );
        }
    }

    /// The Backdrop's picture is part of the lower part; a theme's plain black is not drawn
    /// over it (the words go over the picture), and any other theme colour still is.
    #[test]
    fn the_backdrops_picture_is_in_the_lower_part_and_shows_through_a_plain_black_theme() {
        let photo = Picture::from_rgba(2, 2, vec![255; 16]).expect("picture");
        let other = Picture::from_rgba(2, 2, vec![255; 16]).expect("picture");
        let words = slide("We lift our voices", None);
        let black = Theme { background: Some(Rgba { r: 0, g: 0, b: 0, a: 255 }), ..Theme::builtin() };
        let blue = Theme { background: Some(Rgba { r: 0, g: 0, b: 90, a: 255 }), ..Theme::builtin() };
        let plain = Layers { slide: Some(&words), ..Layers::default() };
        let with = |picture, fit| Layers { backdrop_picture: Some((picture, fit)), ..plain };
        let of = |layers: &Layers, theme: &Theme| under_of(layers, theme, 1920, 1080);
        assert_ne!(of(&plain, &black), of(&with(&photo, ImageFit::Fill), &black), "the picture");
        assert_ne!(of(&with(&photo, ImageFit::Fill), &black), of(&with(&other, ImageFit::Fill), &black));
        assert_ne!(of(&with(&photo, ImageFit::Fill), &black), of(&with(&photo, ImageFit::Fit), &black), "its fit");
        // Without it a theme's colour is drawn as ever, plain black too.
        assert!(theme_colour_drawn(&plain, &black) && theme_colour_drawn(&plain, &blue));
        // With it, plain black (or no colour) leaves the picture showing; a colour covers it.
        assert!(!theme_colour_drawn(&with(&photo, ImageFit::Fill), &black));
        assert!(theme_colour_drawn(&with(&photo, ImageFit::Fill), &blue));
        assert_eq!(of(&with(&photo, ImageFit::Fill), &black).colour, None);
        assert_eq!(of(&with(&photo, ImageFit::Fill), &blue).colour, blue.background);
        // The drawing itself: the picture adds to the lower part, with a slide up or not.
        let bare = build_under(&Layers::default(), &black, 1920, 1080);
        let shown = build_under(
            &Layers { backdrop_picture: Some((&photo, ImageFit::Fill)), ..Layers::default() },
            &black,
            1920,
            1080,
        );
        assert!(shown.encoding().n_paths > bare.encoding().n_paths, "the picture is drawn");
    }

    #[test]
    fn the_editors_backdrop_shows_only_through_no_background_or_plain_black() {
        // No background colour, or the plain black a screen is anyway: the backdrop shows.
        assert!(plain_black(None));
        assert!(plain_black(Some(Rgba { r: 0, g: 0, b: 0, a: 255 })));
        // A theme's own colour, even a dark one or a see-through black, is drawn as on screen.
        assert!(!plain_black(Some(Rgba { r: 10, g: 20, b: 30, a: 255 })));
        assert!(!plain_black(Some(Rgba { r: 0, g: 0, b: 1, a: 255 })));
        assert!(!plain_black(Some(Rgba { r: 0, g: 0, b: 0, a: 128 })));
        // The editor's picture draws the same words as a screen's, over either backdrop, and
        // a screen's own scene is built without any of it.
        let mut fonts = Fonts::new();
        let theme = Theme::builtin();
        let slide = slide("We lift our voices", None);
        let layers = Layers {
            media_fit: ImageFit::Fill,
            media: None,
            slide: Some(&slide),
            overlay: None,
            time: 0.0,
            backdrop: None,
            backdrop_picture: None,
            mask: [0.0; 4],
            ndi_media: None,
            announcement: None,
            waiting: None,
            placement: Placement::default(),
        };
        let on_screen = build_layers(&mut fonts, &layers, &theme, 1920, 1080);
        let greys = [Rgba { r: 28, g: 28, b: 28, a: 255 }, Rgba { r: 42, g: 42, b: 42, a: 255 }];
        for backdrop in [
            EditorBackdrop::Colour(Rgba { r: 0xb9, g: 0xb9, b: 0xb9, a: 255 }),
            EditorBackdrop::Checker { square: 80.0, colours: greys },
        ] {
            let edited = build_layers_for_editor(&mut fonts, &layers, &theme, backdrop, 1920, 1080);
            assert_eq!(edited.overflow, on_screen.overflow, "{backdrop:?}");
        }
    }

    fn slide(primary: &str, translation: Option<&str>) -> Slide {
        let mut boxes = vec![Object::text(Role::primary(), primary)];
        if let Some(t) = translation {
            boxes.push(Object::text(Role::translation(), t));
        }
        Slide::new(boxes)
    }

    fn overflows(slide: &Slide) -> bool {
        build_scene(&mut Fonts::new(), Some(slide), &Theme::builtin(), 1920, 1080).overflow
    }

    #[test]
    fn a_layouts_shapes_are_drawn_behind_the_words_or_in_front_as_its_template_keeps_them() {
        let mut theme = Theme::builtin();
        let (band, logo) = (Object::shape(sp_model::Shape::Rectangle), Object::shape(sp_model::Shape::Ellipse));
        theme.templates[0].objects = vec![band.clone(), logo.clone()];
        theme.templates[0].in_front = vec![logo.id];
        let song = slide("Words", Some("Слова"));
        let ids = |layer: Option<Slide>| layer.map(|s| s.objects.iter().map(|o| o.id).collect::<Vec<_>>());
        assert_eq!(ids(layout_layer(&song, &theme, false)), Some(vec![band.id]));
        assert_eq!(ids(layout_layer(&song, &theme, true)), Some(vec![logo.id]));
        // Every one of them, for what they show.
        assert_eq!(ids(layout_objects(&song, &theme)), Some(vec![band.id, logo.id]));
        // None kept in front: none drawn there.
        theme.templates[0].in_front.clear();
        assert_eq!(ids(layout_layer(&song, &theme, true)), None);
    }

    #[test]
    fn a_templates_fixed_text_is_drawn_with_its_layout_on_every_slide_it_draws() {
        // As the Theme Editor leaves it: a text box with no role, added last, so in front.
        let mut theme = Theme::builtin();
        let mut label = Object::text(Role::primary(), "Welcome");
        label.role = None;
        label.frame = Some(SlideRect { x: 100.0, y: 40.0, w: 600.0, h: 90.0 });
        let mut edited = theme.templates[0].as_slide("Text");
        edited.objects.push(label.clone());
        theme.templates[0] = theme.templates[0].with_slide(&edited);
        let song = slide("Words", Some("Слова"));
        // It is among what the layout draws in front of the song's words, with its own words,
        // and has a look to be drawn with.
        let in_front = layout_layer(&song, &theme, true).expect("the layout has something in front");
        let [drawn] = in_front.objects.as_slice() else { panic!("one object") };
        assert_eq!((drawn.id, drawn.as_text()), (label.id, Some("Welcome")));
        let template = theme.template_for(&in_front).expect("the layout's template");
        assert_eq!(template.id, theme.templates[0].id);
        assert!(template.text_style(None, drawn.text_style().expect("text")).is_some());
        // The picture with it is not the picture without it.
        let runs_of_letters = |theme: &Theme| {
            build_scene(&mut Fonts::new(), Some(&song), theme, 1920, 1080).scene.encoding().resources.patches.len()
        };
        assert!(runs_of_letters(&theme) > runs_of_letters(&Theme::builtin()));
        // A song in one language is drawn with another template, which has none.
        assert!(layout_layer(&slide("Words", None), &theme, true).is_none());
    }

    #[test]
    fn fit_rect_same_shape() {
        assert_eq!(fit_rect(1920, 1080), (0.0, 0.0, 1920.0, 1080.0));
    }

    #[test]
    fn fit_rect_4_3_letterboxes() {
        let (x, y, w, h) = fit_rect(1600, 1200);
        assert_eq!((x, w), (0.0, 1600.0));
        assert_eq!(h, 900.0);
        assert_eq!(y, 150.0);
    }

    #[test]
    fn fit_rect_wide_pillarboxes() {
        let (x, _, w, h) = fit_rect(3840, 1080);
        assert_eq!((w, h), (1920.0, 1080.0));
        assert_eq!(x, 960.0);
    }

    const SIZES: [(u32, u32); 12] = [
        (1920, 1080),
        (3840, 2160),
        (1280, 720),
        (1920, 384),
        (2432, 640),
        (3840, 1080),
        (2688, 1152),
        (256, 1152),
        (1600, 1200),
        (1366, 768),
        (1, 1),
        (0, 0),
    ];

    #[test]
    fn the_whole_slide_is_placed_exactly_as_ever_whatever_the_screens_shape() {
        for (w, h) in SIZES {
            for screen in [None, Some((1920, 384)), Some((w, h))] {
                let placement = Placement { placing: Placing::Whole, screen };
                assert_eq!(placement.slide_area(w, h), fit_rect(w, h), "{w}x{h}");
                assert_eq!(placement.screen_area(w, h), (0.0, 0.0, f64::from(w), f64::from(h)));
                for fit in ImageFit::ALL {
                    assert_eq!(placement.background_area((4000, 300), fit, w, h), None);
                }
            }
        }
    }

    #[test]
    fn a_filled_16_9_screen_is_the_same_as_one_showing_the_whole_slide() {
        for keep in Keep::ALL {
            for (w, h) in [(1920, 1080), (3840, 2160), (1280, 720), (640, 360)] {
                let placement = Placement { placing: Placing::Fill(keep), screen: None };
                assert_eq!(placement.slide_area(w, h), fit_rect(w, h));
            }
        }
    }

    #[test]
    fn a_filled_screen_is_covered_and_keeps_the_part_asked_for() {
        for (w, h) in SIZES {
            for keep in Keep::ALL {
                let placement = Placement { placing: Placing::Fill(keep), screen: None };
                let (x, y, wide, tall) = placement.slide_area(w, h);
                let (tw, th) = (f64::from(w), f64::from(h));
                assert!(x <= 0.0 && y <= 0.0 && x + wide >= tw - 1e-9 && y + tall >= th - 1e-9, "{w}x{h}");
                assert!((wide * 1080.0 - tall * 1920.0).abs() < 1e-6, "keeps its shape at {w}x{h}");
            }
        }
        let at = |keep, w, h| Placement { placing: Placing::Fill(keep), screen: None }.slide_area(w, h);
        // A wider screen: the top, the middle or the bottom.
        assert_eq!(at(Keep::Start, 1920, 384), (0.0, 0.0, 1920.0, 1080.0));
        assert_eq!(at(Keep::Middle, 1920, 384), (0.0, -348.0, 1920.0, 1080.0));
        assert_eq!(at(Keep::End, 1920, 384), (0.0, -696.0, 1920.0, 1080.0));
        // A taller one: the left, the middle or the right.
        assert_eq!(at(Keep::Start, 256, 1152), (0.0, 0.0, 2048.0, 1152.0));
        assert_eq!(at(Keep::Middle, 256, 1152), (-896.0, 0.0, 2048.0, 1152.0));
        assert_eq!(at(Keep::End, 256, 1152), (-1792.0, 0.0, 2048.0, 1152.0));
    }

    #[test]
    fn a_background_as_wide_as_a_filled_screen_shows_whole_and_a_16_9_one_goes_with_the_slide() {
        for keep in Keep::ALL {
            let placement = Placement { placing: Placing::Fill(keep), screen: None };
            for (w, h) in [(2432, 640), (3840, 1080), (256, 1152)] {
                let whole = Some((0.0, 0.0, f64::from(w), f64::from(h)));
                let area = |picture| placement.background_area(picture, ImageFit::Fill, w, h);
                assert_eq!(area((w, h)), whole, "{w}x{h}");
                assert_eq!(area((w * 2, h * 2)), whole, "{w}x{h} twice as fine");
                assert_eq!(area((1920, 1080)), Some(placement.slide_area(w, h)));
            }
        }
    }

    /// Whichever part of the slide is kept: none of the picture is cut off, it keeps its shape,
    /// is as large as fits, and is in the middle.
    #[test]
    fn a_picture_shown_whole_is_whole_on_a_filled_screen_of_any_shape() {
        for keep in Keep::ALL {
            let placement = Placement { placing: Placing::Fill(keep), screen: None };
            for (w, h) in [(1920, 1080), (1920, 384), (2432, 640), (256, 1152)] {
                for picture in [(886, 1920), (1920, 886), (1440, 1080), (1920, 1080)] {
                    let what = format!("{picture:?} on {w}x{h} {keep:?}");
                    let (x, y, wide, tall) = placement.background_area(picture, ImageFit::Fit, w, h).expect("placed");
                    let (tw, th) = (f64::from(w), f64::from(h));
                    assert!(x >= 0.0 && y >= 0.0 && x + wide <= tw + 1e-9 && y + tall <= th + 1e-9, "{what}");
                    assert!((wide - tw).abs() < 1e-9 || (tall - th).abs() < 1e-9, "as large as fits: {what}");
                    let shape = f64::from(picture.0) / f64::from(picture.1);
                    assert!((wide / tall - shape).abs() < 1e-9, "its own shape: {what}");
                    let middle = (x + wide / 2.0 - tw / 2.0, y + tall / 2.0 - th / 2.0);
                    assert!(middle.0.abs() < 1e-9 && middle.1.abs() < 1e-9, "in the middle: {what}");
                }
            }
            // One stretched over the slide goes with the slide.
            assert_eq!(placement.background_area((886, 1920), ImageFit::Stretch, 1920, 384), None);
        }
    }

    #[test]
    fn a_filled_screen_keeps_its_shape_in_a_preview() {
        let wall = Placement { placing: Placing::Fill(Keep::Middle), screen: Some((1920, 384)) };
        assert_eq!(wall.screen_area(640, 360), (0.0, 116.0, 640.0, 128.0));
        assert_eq!(wall.slide_area(640, 360), (0.0, 0.0, 640.0, 360.0));
        let tall = Placement { placing: Placing::Fill(Keep::Start), screen: Some((256, 1152)) };
        assert_eq!(tall.screen_area(640, 360), (280.0, 0.0, 80.0, 360.0));
        assert_eq!(tall.slide_area(640, 360), (280.0, 0.0, 640.0, 360.0));
        // A shape of nothing is no shape.
        let none = Placement { placing: Placing::Fill(Keep::Middle), screen: Some((0, 5)) };
        assert_eq!(none.screen_area(640, 360), (0.0, 0.0, 640.0, 360.0));
    }

    /// A slide's lower part is another one on a screen it fills, and media that fills it is all
    /// that is seen there, whatever the screen's shape.
    #[test]
    fn the_lower_part_goes_with_the_screens_placing() {
        let theme = Theme { background: None, ..Theme::builtin() };
        let video = Picture::from_rgba(2, 2, vec![255; 16]).expect("picture");
        let grey = Rgba { r: 9, g: 9, b: 9, a: 255 };
        let of = |placing, screen| {
            let placement = Placement { placing, screen };
            let layers = Layers {
                media: Some(&video),
                media_fit: ImageFit::Fill,
                backdrop: Some(grey),
                placement,
                ..Layers::default()
            };
            under_of(&layers, &theme, 1920, 384)
        };
        let whole = of(Placing::Whole, None);
        assert_eq!(whole, of(Placing::Whole, Some((100, 100))), "the shape makes no difference then");
        assert_ne!(whole, of(Placing::Fill(Keep::Middle), None));
        assert_ne!(of(Placing::Fill(Keep::Start), None), of(Placing::Fill(Keep::Middle), None));
        assert_eq!(whole.media_alone(), None, "the screen's grey is beside it");
        assert_eq!(of(Placing::Fill(Keep::Middle), None).media_alone(), Some(ImageFit::Fill));
    }

    /// A lone picture has a place on whole pixels, inside the target and cut nowhere, over one
    /// flat colour; anything else under a slide is the renderer's to draw. It may be clear in
    /// places, so what is under it counts even where it covers everything.
    #[test]
    fn media_is_drawn_without_the_renderer_only_where_it_is_one_whole_picture_on_one_colour() {
        let black = Rgba::BLACK;
        let red = Rgba { r: 200, ..black };
        let none = UnderOf {
            size: (1920, 1080),
            backdrop: None,
            backdrop_picture: None,
            colour: None,
            ndi: None,
            media: None,
            theme_picture: None,
            waiting: None,
            placement: Placement::default(),
        };
        assert_eq!(none.lone_media((1920, 1080)), None, "no media");
        let input = |fit| UnderOf { ndi: Some(("camera".to_owned(), fit)), ..none.clone() };
        let video = |fit| UnderOf { media: Some((7, fit)), ..none.clone() };
        let all = [0, 0, 1920, 1080];
        for of in [input(ImageFit::Fill), video(ImageFit::Fill)] {
            let at = |of: &UnderOf, size| of.lone_media(size).map(|lone| (lone.place, lone.base));
            assert_eq!(at(&of, (1920, 1080)), Some((all, black)));
            assert_eq!(at(&of, (1280, 720)), Some((all, black)), "made larger");
            assert_eq!(at(&of, (3840, 2160)), Some((all, black)), "made smaller");
            assert_eq!(at(&of, (1440, 1080)), None, "cut at the top and bottom");
            assert_eq!(at(&of, (0, 0)), None);
            // A target of another shape: beside the slide it is black, or the Backdrop's colour.
            let wide = UnderOf { size: (2560, 1080), ..of.clone() };
            assert_eq!(at(&wide, (1920, 1080)), Some(([320, 0, 1920, 1080], black)));
            let on_red = UnderOf { backdrop: Some(red), ..wide.clone() };
            assert_eq!(at(&on_red, (1920, 1080)), Some(([320, 0, 1920, 1080], red)));
            // The slide's edges between two pixels: the renderer softens them.
            assert_eq!(at(&UnderOf { size: (1366, 768), ..of.clone() }, (1920, 1080)), None);
            // The theme's colour fills the slide, which is all of this target and not of a wider one.
            let themed = UnderOf { colour: Some(red), ..wide.clone() };
            assert_eq!(at(&themed, (1920, 1080)), None, "two colours, or a colour beside black");
            assert_eq!(at(&UnderOf { colour: Some(black), ..wide.clone() }, (1920, 1080)).map(|at| at.1), Some(black));
            let waiting = UnderOf { waiting: Some(1), ..of.clone() };
            assert_eq!(at(&waiting, (1920, 1080)), None);
            // A wall the slide fills, a picture of the wall's own shape, and one that is cut there.
            let fill = Placement { placing: Placing::Fill(Keep::Middle), screen: None };
            let wall = UnderOf { size: (1920, 384), placement: fill, ..of.clone() };
            assert_eq!(at(&wall, (1920, 384)), Some(([0, 0, 1920, 384], black)));
            assert_eq!(at(&wall, (1920, 1080)), None);
        }
        for of in [input(ImageFit::Fit), video(ImageFit::Fit)] {
            let red_slide = UnderOf { colour: Some(red), ..of.clone() };
            let pillars = LoneMedia { place: [240, 0, 1440, 1080], base: black };
            assert_eq!(of.lone_media((1440, 1080)), Some(pillars));
            assert_eq!(red_slide.lone_media((1440, 1080)), Some(LoneMedia { base: red, ..pillars }));
            let pictured = UnderOf { backdrop_picture: Some((3, ImageFit::Fill)), ..of };
            assert_eq!(pictured.lone_media((1440, 1080)), None);
        }
        for of in [input(ImageFit::Stretch), video(ImageFit::Stretch)] {
            assert_eq!(of.lone_media((500, 500)).map(|lone| lone.place), Some(all));
            let pictured = UnderOf { backdrop_picture: Some((3, ImageFit::Fill)), ..of.clone() };
            assert_eq!(pictured.lone_media((500, 500)), None, "it may show through");
            let on_red = UnderOf { backdrop: Some(red), ..of };
            assert_eq!(on_red.lone_media((500, 500)), Some(LoneMedia { place: all, base: red }));
        }
        let clear = Rgba { a: 0, ..black };
        let see_through = UnderOf { backdrop: Some(clear), ..input(ImageFit::Fill) };
        assert_eq!(see_through.lone_media((1920, 1080)), None, "nothing solid under it");
    }

    #[test]
    fn fit_rect_zero_target_does_not_panic() {
        assert_eq!(fit_rect(0, 0), (0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn short_text_does_not_overflow() {
        assert!(!overflows(&slide("Light rises\nover the hills", Some("Свет встаёт\nнад холмами"))));
    }

    #[test]
    fn many_lines_shrink_and_fit() {
        assert!(!overflows(&slide(&["A line of words"; 7].join("\n"), None)));
    }

    #[test]
    fn huge_text_overflows_not_panics() {
        assert!(overflows(&slide(&["A line of words"; 40].join("\n"), Some("перевод"))));
        assert!(overflows(&slide(&"W".repeat(400), None)));
    }

    #[test]
    fn every_text_setting_draws() {
        use sp_model::{Caps, TextStyle};
        let mut object = Object::text(Role::primary(), "Light rises\nover the hills");
        object.fill = Some(Rgba { r: 0, g: 0, b: 0, a: 160 });
        let ObjectKind::Text { style, .. } = &mut object.kind else { panic!("a text object") };
        *style = TextStyle {
            valign: Some(VAlign::Bottom),
            caps: Some(Caps::AllCaps),
            underline: Some(true),
            strike: Some(true),
            ..TextStyle::default()
        };
        assert!(!overflows(&Slide::new(vec![object])));
    }

    /// An empty line under a line a little too long for its box is no row of that line.
    #[test]
    fn a_line_with_an_empty_one_under_it_is_kept_on_one_row_like_one_without() {
        let theme = tall(Scaling::TextDown);
        let size = |text: &str| {
            let mut size = 0.0;
            measure_words(&mut Fonts::new(), &slide(text, None), &theme, &mut |_, words| {
                size = words.size;
                true
            });
            size
        };
        let whole = size("Light");
        let line = (2..80).map(|n| ["Light"; 80][..n].join(" ")).find(|line| size(line) < whole).unwrap();
        assert!(size(&line) > whole * KEEP_LINES_DOWN_TO, "only a little too long");
        assert_eq!(size(&format!("{line}\n")), size(&line));
    }

    #[test]
    fn scaling_decides_whether_text_shrinks_grows_or_spills() {
        use sp_model::TextStyle;
        let with = |text: &str, scaling: Scaling| {
            let mut object = Object::text(Role::primary(), text);
            let ObjectKind::Text { style, .. } = &mut object.kind else { panic!("a text object") };
            *style = TextStyle { scaling: Some(scaling), ..TextStyle::default() };
            Slide::new(vec![object])
        };
        let long = ["A line of words"; 9].join("\n");
        assert!(!overflows(&with(&long, Scaling::TextDown)));
        assert!(overflows(&with(&long, Scaling::None)));
        assert!(overflows(&with(&long, Scaling::TextUp)));
        assert!(!overflows(&with(&long, Scaling::TextUpOrDown)));
        assert!(!overflows(&with("Short", Scaling::TextUp)));
    }

    #[test]
    fn a_line_a_little_too_long_stays_on_one_row_and_a_paragraph_wraps() {
        let mut fonts = Fonts::new();
        let style = Theme::builtin().templates[0].boxes[0].clone();
        let rect = SlideRect { x: 0.0, y: 0.0, w: 1728.0, h: 700.0 };
        // At the box's size this line takes two rows; made a little smaller it fits on one.
        let line = "Filled with His goodness, lost in His love";
        let full = lay_out(&mut fonts, line, &[], &style, style.size, rect.w);
        assert!(full.len() > 1, "the test needs a line that wraps at full size");
        let (Block { layout, .. }, _, size) =
            fit(&mut fonts, (&format!("{line}\nThis is my story, this is my song"), &[], &[]), &style, rect);
        assert_eq!(layout.len(), 2, "each written line on one row");
        assert!(size < style.size && size >= style.size * KEEP_LINES_DOWN_TO);
        // A paragraph far too long for one row wraps at its size, as before.
        let paragraph = "For God so loved the world, that he gave his only begotten Son, that whosoever believeth in him should not perish";
        let (Block { layout, .. }, _, size) = fit(&mut fonts, (paragraph, &[], &[]), &style, rect);
        assert!(layout.len() > 1);
        assert_eq!(size, style.size);
    }

    #[test]
    fn text_fitted_again_comes_out_the_same_from_memory() {
        let mut fonts = Fonts::new();
        let style = Theme::builtin().templates[0].boxes[0].clone();
        let rect = SlideRect { x: 0.0, y: 0.0, w: 900.0, h: 300.0 };
        let text = "A long line of words that has to be made smaller to fit inside a small box on the slide";
        let (first, first_over, first_size) = fit(&mut fonts, (text, &[], &[]), &style, rect);
        assert!(first_size < style.size, "the test needs text that is shrunk");
        assert_eq!(fonts.fitted_size((text, &[], &[]), &style, (rect.w, rect.h)), Some(first_size));
        let (again, again_over, again_size) = fit(&mut fonts, (text, &[], &[]), &style, rect);
        assert_eq!((again_size, again_over, again.layout.len()), (first_size, first_over, first.layout.len()));
        // Another box size, or other words, is fitted afresh.
        assert_eq!(fonts.fitted_size((text, &[], &[]), &style, (rect.w, rect.h + 1.0)), None);
        assert_eq!(fonts.fitted_size(("Other words", &[], &[]), &style, (rect.w, rect.h)), None);
    }

    #[test]
    fn a_hidden_object_is_not_drawn() {
        let mut slide = slide(&["A line of words"; 40].join("\n"), None);
        assert!(overflows(&slide));
        slide.objects[0].hidden = true;
        assert!(!overflows(&slide));
    }

    #[test]
    fn empty_slide_builds() {
        let mut fonts = Fonts::new();
        let theme = Theme::builtin();
        assert!(!build_scene(&mut fonts, None, &theme, 1920, 1080).overflow);
        assert!(!build_scene(&mut fonts, Some(&Slide::new(vec![])), &theme, 1920, 1080).overflow);
        assert!(!build_scene(&mut fonts, None, &theme, 0, 0).overflow);
    }

    #[test]
    fn a_screen_draws_no_words_its_template_has_no_box_for() {
        // What is drawn: how many shapes, and how many runs of letters.
        let drawn_under = |slide: &Slide, theme: &Theme| {
            let built = build_scene(&mut Fonts::new(), Some(slide), theme, 1920, 1080);
            (built.scene.encoding().n_paths, built.scene.encoding().resources.patches.len())
        };
        // A passage in three languages, and the same without the third.
        let (words, reference) = (Role("spanish".to_owned()), Role("spanish-reference".to_owned()));
        let objects = [
            (Role::primary(), "Words of the first"),
            (Role::translation(), "Words of the second"),
            (words.clone(), "Words of the third"),
            (Role::reference(), "First 1:1"),
            (Role::translation_reference(), "Second 1:1"),
            (reference.clone(), "Third 1:1"),
        ];
        let passage = Slide {
            template: Some(sp_model::BIBLE_TEMPLATE),
            ..Slide::new(objects.into_iter().map(|(role, text)| Object::text(role, text)).collect())
        };
        let third = |object: &Object| object.role == Some(words.clone()) || object.role == Some(reference.clone());
        let two = Slide { objects: passage.objects.iter().filter(|o| !third(o)).cloned().collect(), ..passage.clone() };
        // Two languages with their references: the third is drawn nowhere, not in the main box.
        let four = Theme::builtin_bible();
        assert_eq!(four.templates[0].boxes.len(), 4);
        assert_eq!(drawn_under(&passage, &four), drawn_under(&two, &four), "the third language is left off");
        // Six boxes: it is drawn, in its own.
        let mut six = four.clone();
        let more = [(Role::translation(), words.clone()), (Role::translation_reference(), reference.clone())]
            .map(|(like, role)| BoxStyle { role, ..six.templates[0].style_for(&like).unwrap().clone() });
        six.templates[0].boxes.extend(more);
        let (all, without) = (drawn_under(&passage, &six), drawn_under(&two, &six));
        assert!(all.1 > without.1, "drawn in boxes of its own: {all:?} {without:?}");
        // A text box with no role is drawn as ever, in the main box.
        let mut own = Object::text(Role::primary(), "A box of my own");
        own.role = None;
        let with_own = Slide { objects: passage.objects.iter().cloned().chain([own]).collect(), ..passage.clone() };
        let (mine, theirs) = (drawn_under(&with_own, &four), drawn_under(&passage, &four));
        assert!(mine.1 > theirs.1, "{mine:?} {theirs:?}");
    }

    #[test]
    fn a_slide_on_blank_draws_only_its_own_objects() {
        let plain = Theme::builtin();
        let blank = plain.templates.iter().find(|template| template.free_form).unwrap();
        let mut theme = plain.clone();
        theme.background = Some(Rgba::rgb(20, 40, 60));
        theme.templates[0].objects.push(Object::shape(sp_model::Shape::Ellipse));
        let mut slide = slide("Theme words", Some("More theme words"));
        slide.template = Some(blank.id);
        let empty = blank.as_slide("Sample");
        assert_eq!(drawn_scene(&slide, &theme), drawn_scene(&empty, &plain));
        assert!(theme.left_out_of(&slide).unwrap().1.contains(&Role::primary()));

        let mut placed = Object::text(Role::primary(), "Placed words");
        placed.frame = Some(SlideRect { x: 10.0, y: 20.0, w: 700.0, h: 150.0 });
        let mut unassigned = Object::text(Role::primary(), "Added words");
        unassigned.role = None;
        let own =
            Slide { objects: vec![placed, unassigned, Object::shape(sp_model::Shape::Rectangle)], ..empty.clone() };
        slide.objects.extend(own.objects.iter().cloned());
        assert_eq!(drawn_scene(&slide, &theme), drawn_scene(&own, &plain));
        let without = |index| {
            let mut objects = own.objects.clone();
            objects.remove(index);
            Slide { objects, ..own.clone() }
        };
        for index in 0..own.objects.len() {
            assert_ne!(drawn_scene(&own, &plain), drawn_scene(&without(index), &plain));
        }

        slide.objects[0].build_in = Some(sp_model::Build::of(sp_model::BuildEffect::Zoom));
        let clock = sp_model::BuildClock { step: 0, since_on: Some(0.1), since_step: 0.0 };
        let (building, _) = slide.built(&theme, clock);
        assert_eq!(drawn_scene(&building, &theme), drawn_scene(&own, &plain));
    }

    #[test]
    fn a_text_box_draws_its_own_fill_in_place_of_the_templates_fill() {
        let plain = Theme::builtin();
        let mut theme = plain.clone();
        let inherited = Rgba::rgb(20, 40, 60);
        for template in &mut theme.templates {
            for style in &mut template.boxes {
                style.background = Some(inherited);
            }
        }
        let original = slide("Words", None);
        let mut filled = original.clone();
        filled.objects[0].fill = Some(inherited);
        assert_eq!(drawn_scene(&original, &theme), drawn_scene(&filled, &plain));
        assert_ne!(drawn_scene(&original, &theme), drawn_scene(&original, &plain));

        for template in &mut theme.templates {
            for style in &mut template.boxes {
                style.background_gradient =
                    Some(sp_model::Gradient { kind: sp_model::GradientKind::Linear, ..sp_model::Gradient::default() });
            }
        }
        filled.objects[0].fill = Some(Rgba::rgb(80, 100, 160));
        assert_eq!(drawn_scene(&filled, &theme), drawn_scene(&filled, &plain));
        assert_ne!(drawn_scene(&filled, &theme), drawn_scene(&original, &theme));
    }

    #[test]
    fn a_songs_translation_is_not_drawn_under_a_template_with_only_a_main_box() {
        // A song with a translation, on a screen whose template has only a main box: the main
        // language's words alone are drawn.
        let mut main_only = Theme::builtin();
        let main = main_only.templates[1].style_for(&Role::primary()).unwrap().clone();
        main_only.templates = vec![sp_model::ThemeTemplate { boxes: vec![main], ..main_only.templates[1].clone() }];
        let song = slide("Words", Some("Palabras"));
        let drawn = |theme: &Theme| {
            let painted = draw_objects(&mut Scene::new(), &mut Fonts::new(), Affine::IDENTITY, &song, theme, 0.0);
            painted.words.iter().map(|(at, _, _)| song.objects[*at].role.clone()).collect::<Vec<_>>()
        };
        assert_eq!(drawn(&main_only), [Some(Role::primary())]);
        assert_eq!(drawn(&Theme::builtin()), [Some(Role::primary()), Some(Role::translation())]);
    }

    #[test]
    fn a_role_the_theme_does_not_know_is_placed_like_the_main_language() {
        let s = Slide::new(vec![Object::text(Role("notes".to_owned()), "Hello")]);
        let theme = Theme::builtin();
        assert_eq!(object_frame(&s, &s.objects[0], &theme), theme.place_on(&s, Some(&Role::primary())));
    }

    /// A missing letter is drawn as an empty box, which the picture tests could mistake for
    /// text. Glyph 0 is the font's "no such letter" box.
    #[test]
    fn latin_russian_and_ukrainian_letters_all_have_glyphs() {
        let text =
            "ABCXYZ abcxyz 0123456789 АБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯ абвгдеёжзийклмнопрстуфхцчшщъыьэюя ҐґЄєІіЇї";
        let theme = Theme::builtin();
        let layout = lay_out(&mut Fonts::new(), text, &[], &theme.templates[0].boxes[0], 40.0, 100_000.0);
        let mut glyphs = 0;
        for line in layout.lines() {
            for item in line.items() {
                if let PositionedLayoutItem::GlyphRun(run) = item {
                    for glyph in run.glyphs() {
                        glyphs += 1;
                        assert_ne!(glyph.id, 0, "a letter has no glyph in the font that was chosen");
                    }
                }
            }
        }
        assert!(glyphs >= text.chars().filter(|c| !c.is_whitespace()).count());
    }

    #[test]
    fn an_objects_own_place_wins_over_the_themes() {
        let theme = Theme::builtin();
        let mut s = slide("A", Some("Б"));
        assert_eq!(object_frame(&s, &s.objects[0], &theme), theme.templates[0].boxes[0].rect);
        let moved = SlideRect { x: 10.0, y: 20.0, w: 300.0, h: 200.0 };
        s.objects[0].frame = Some(moved);
        assert_eq!(object_frame(&s, &s.objects[0], &theme), moved);
        assert_eq!(object_frame(&s, &s.objects[1], &theme), theme.templates[0].boxes[1].rect);
        // A lone main-language object sits in the theme's centred place.
        let alone = slide("A", None);
        assert_eq!(object_frame(&alone, &alone.objects[0], &theme), theme.templates[1].boxes[0].rect);
    }

    #[test]
    fn spacing_widens_letters_spreads_lines_and_margins_squeeze_the_text() {
        let mut fonts = Fonts::new();
        let theme = Theme::builtin();
        let base = theme.templates[0].boxes[0].clone();
        let text = "Light rises\nover the hills";
        let plain = lay_out(&mut fonts, text, &[], &base, 60.0, 10_000.0);
        let spaced = BoxStyle { letter_spacing: 10.0, ..base.clone() };
        assert!(lay_out(&mut fonts, text, &[], &spaced, 60.0, 10_000.0).width() > plain.width() + 50.0);
        let tall = BoxStyle { line_height: 2.0, ..base.clone() };
        assert!(lay_out(&mut fonts, text, &[], &tall, 60.0, 10_000.0).height() > plain.height() * 1.4);
        // Text that fits its box no longer fits once wide margins are kept clear inside it.
        let fixed = |margins| {
            let look = BoxStyle { margins, scaling: Scaling::None, ..base.clone() };
            let mut object = Object::text(Role::primary(), "Light rises over the hills");
            let ObjectKind::Text { style, .. } = &mut object.kind else { panic!("a text object") };
            *style = sp_model::TextStyle::all(&look);
            object.frame = Some(SlideRect { x: 100.0, y: 100.0, w: 1700.0, h: 300.0 });
            build_scene(&mut Fonts::new(), Some(&Slide::new(vec![object])), &theme, 1920, 1080).overflow
        };
        assert!(!fixed([0.0; 4]));
        assert!(fixed([600.0, 120.0, 600.0, 120.0]));
    }

    /// What each run of a layout is drawn with: size, font, how the font is set, slant, and
    /// whether it is underlined or has its own colour.
    type Drawn = (f32, u64, Vec<i16>, bool, bool, bool, Option<Rgba>);

    fn runs_of(layout: &Layout<Ink>) -> Vec<Drawn> {
        let mut runs = Vec::new();
        for line in layout.lines() {
            for item in line.items() {
                if let PositionedLayoutItem::GlyphRun(run) = item {
                    let synthesis = run.run().synthesis();
                    runs.push((
                        run.run().font_size(),
                        run.run().font().data.id() * 1000 + u64::from(run.run().font().index),
                        run.run().normalized_coords().iter().map(|c| c.to_bits()).collect(),
                        synthesis.embolden(),
                        synthesis.skew().is_some(),
                        run.style().underline.is_some(),
                        run.style().brush.fill,
                    ));
                }
            }
        }
        runs
    }

    #[test]
    fn a_styled_word_is_drawn_differently_from_the_words_beside_it() {
        let mut fonts = Fonts::new();
        let base = BoxStyle { weight: 400, ..Theme::builtin().templates[0].boxes[0].clone() };
        let text = "plain word plain";
        let look = |own: sp_model::SpanStyle| vec![sp_model::TextSpan::new(6, 10, own)];
        let plain = lay_out(&mut fonts, text, &[], &base, base.size, 10_000.0);
        let red = Rgba::rgb(255, 0, 0);
        // Weight and slant need a face for them on this computer; a computer with one face of
        // the theme's font cannot show the difference, so those are tried only where it can.
        let faces = |own: sp_model::SpanStyle| {
            let layout = lay_out(&mut Fonts::new(), text, &look(own), &base, base.size, 10_000.0);
            let runs = runs_of(&layout);
            runs.len() == 3 && runs[1] != runs[0]
        };
        let bold = sp_model::SpanStyle { weight: Some(700), ..Default::default() };
        let slanted = sp_model::SpanStyle { italic: Some(true), ..Default::default() };
        let mut tries = vec![
            ("size", sp_model::SpanStyle { size: Some(base.size * 2.0), ..Default::default() }),
            ("underline", sp_model::SpanStyle { underline: Some(true), ..Default::default() }),
            ("colour", sp_model::SpanStyle { fill: Some(red), ..Default::default() }),
        ];
        for (name, own) in [("bold", bold), ("italic", slanted)] {
            if faces(own.clone()) {
                tries.push((name, own));
            } else {
                // A Mac has them for the theme's font; elsewhere the font may have one face.
                #[cfg(target_os = "macos")]
                panic!("{name} draws like the words beside it");
            }
        }
        for (name, own) in tries {
            let layout = lay_out(&mut fonts, text, &look(own), &base, base.size, 10_000.0);
            let runs = runs_of(&layout);
            assert_eq!(runs.len(), 3, "{name}: before, the word, after: {runs:?}");
            assert_ne!(runs[1], runs[0], "{name}: the word looks like what is before it");
            assert_ne!(runs[1], runs[2], "{name}: the word looks like what is after it");
            assert_eq!(runs[0], runs[2], "{name}: the neighbours differ");
            // The words beside it are drawn as they are with no spans at all.
            assert_eq!(runs[0], runs_of(&plain)[0], "{name}");
        }
        // Bigger letters make the line wider.
        let big = sp_model::SpanStyle { size: Some(base.size * 2.0), ..Default::default() };
        assert!(lay_out(&mut fonts, text, &look(big), &base, base.size, 10_000.0).width() > plain.width() * 1.2);
    }

    #[test]
    fn a_spans_size_shrinks_with_the_box_and_the_rest_follows_the_theme() {
        let mut fonts = Fonts::new();
        let base = Theme::builtin().templates[0].boxes[0].clone();
        let text = "plain word plain";
        let own = sp_model::SpanStyle { size: Some(base.size * 1.5), ..Default::default() };
        let spans = vec![sp_model::TextSpan::new(6, 10, own)];
        // Drawn at half size (as when the text is shrunk to fit), both halve.
        let layout = lay_out(&mut fonts, text, &spans, &base, base.size / 2.0, 10_000.0);
        let sizes: Vec<f32> = runs_of(&layout).iter().map(|run| run.0).collect();
        assert_eq!(sizes, vec![base.size / 2.0, base.size * 0.75, base.size / 2.0]);
        // The theme makes its text bigger: the plain words follow; the word that was given a
        // size by hand keeps it.
        let bigger = BoxStyle { size: base.size * 2.0, ..base.clone() };
        let layout = lay_out(&mut fonts, text, &spans, &bigger, bigger.size, 10_000.0);
        let sizes: Vec<f32> = runs_of(&layout).iter().map(|run| run.0).collect();
        assert_eq!(sizes, vec![base.size * 2.0, base.size * 1.5, base.size * 2.0]);
    }

    #[test]
    fn a_slide_with_styled_words_builds_fits_and_fits_again_the_same() {
        let theme = Theme::builtin();
        let mut object = Object::text(Role::primary(), ["A line of words in a verse"; 9].join("\n"));
        if let ObjectKind::Text { spans, .. } = &mut object.kind {
            let red =
                sp_model::SpanStyle { fill: Some(Rgba::rgb(255, 0, 0)), underline: Some(true), ..Default::default() };
            *spans = vec![
                sp_model::TextSpan::new(0, 6, sp_model::SpanStyle { weight: Some(800), ..Default::default() }),
                sp_model::TextSpan::new(10, 20, red),
            ];
        }
        let slide = Slide::new(vec![object]);
        let mut fonts = Fonts::new();
        let first = build_scene(&mut fonts, Some(&slide), &theme, 1920, 1080);
        let again = build_scene(&mut fonts, Some(&slide), &theme, 1920, 1080);
        assert_eq!(first.overflow, again.overflow);
        assert!(!first.overflow, "nine lines shrink to fit");
        // Different spans are not served the size another set was fitted to.
        let mut other = slide.clone();
        if let ObjectKind::Text { spans, .. } = &mut other.objects[0].kind {
            spans[0].style.size = Some(400.0);
        }
        assert!(build_scene(&mut fonts, Some(&other), &theme, 1920, 1080).overflow, "huge words do not fit nine lines");
    }

    #[test]
    fn spans_that_cut_through_clusters_or_run_past_the_words_do_not_panic() {
        // A letter with a combining mark, a family emoji joined by zero-width joiners, and a
        // Cyrillic word; spans start and stop inside them, and past the end.
        let text = "e\u{301}x \u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467} слово";
        let length = text.chars().count();
        let base = Theme::builtin().templates[0].boxes[0].clone();
        let style = sp_model::SpanStyle { size: Some(40.0), weight: Some(700), ..Default::default() };
        let mut fonts = Fonts::new();
        for start in 0..=length + 2 {
            for end in start..=length + 4 {
                let spans = vec![sp_model::TextSpan::new(start, end, style.clone())];
                lay_out(&mut fonts, text, &spans, &base, base.size, 800.0);
            }
        }
        // Spans that were never normalized (out of order, overlapping) still lay out.
        let loose = vec![
            sp_model::TextSpan::new(5, 9, style.clone()),
            sp_model::TextSpan::new(1, 7, style.clone()),
            sp_model::TextSpan::new(3, 3, style),
        ];
        lay_out(&mut fonts, text, &loose, &base, base.size, 800.0);
    }

    #[test]
    fn a_box_set_to_fit_its_text_grows_about_its_middle() {
        let mut fonts = Fonts::new();
        let look = BoxStyle { scaling: Scaling::ContainerUpOrDown, ..Theme::builtin().templates[0].boxes[0].clone() };
        let place = SlideRect { x: 100.0, y: 400.0, w: 1600.0, h: 100.0 };
        let grown = fitted_container(&mut fonts, ("One\nTwo\nThree", &[], &[]), &look, place);
        assert!(grown.h > 300.0, "{grown:?}");
        assert!((grown.y + grown.h / 2.0 - 450.0).abs() < 0.5, "about its middle");
        assert_eq!((grown.x, grown.w), (place.x, place.w));
    }

    /// Words typed on the slide get their caret from [`crate::edit::text_place`]: it must say the
    /// words lie where a drawing of the slide laid them, at the size it fitted them to.
    #[test]
    fn words_typed_on_the_slide_lie_where_the_slide_draws_them() {
        let paragraph = "and every valley sings ".repeat(14);
        let spaced = {
            let mut theme = tall(Scaling::TextDown);
            for look in theme.templates.iter_mut().flat_map(|template| &mut template.boxes) {
                look.paragraph_spacing = 30.0;
                look.caps = sp_model::Caps::AllCaps;
                look.list = sp_model::ListStyle::Bullets;
            }
            theme
        };
        let marked = |words: &str| Slide { end_mark: Some(FLOOR), ..slide(words, None) };
        let cases: Vec<(&str, Slide, Theme)> = vec![
            ("one line", slide("Light rises over the hills", None), Theme::builtin()),
            (
                "two languages",
                slide("Light rises\nover the hills", Some("Other words\nfor the same")),
                Theme::builtin(),
            ),
            ("a paragraph that wraps", slide(paragraph.trim(), None), tall(Scaling::None)),
            ("a paragraph made smaller", slide(&paragraph.repeat(3), None), tall(Scaling::TextDown)),
            ("words made bigger", slide("Light", None), tall(Scaling::TextUp)),
            ("a full last slide with its mark", marked(&lines(10)), tall(Scaling::TextDown)),
            ("a last slide with room for its mark", marked(&lines(3)), tall(Scaling::TextDown)),
            ("a box fitted to its text", slide("One\nTwo\nThree", None), tall(Scaling::ContainerUpOrDown)),
            ("spaced, in capitals, with bullets", slide("One\nTwo and more\nThree", None), spaced),
        ];
        for (said, song, theme) in cases {
            let drawn = draw_objects(&mut Scene::new(), &mut Fonts::new(), Affine::IDENTITY, &song, &theme, 0.0);
            assert!(!drawn.words.is_empty(), "{said}: words were drawn");
            for (at, laid, _) in &drawn.words {
                let shown = theme.shown(&song);
                let id = shown.objects[*at].id;
                let place = crate::edit::text_place(&mut Fonts::new(), &song, &theme, id)
                    .unwrap_or_else(|| panic!("{said}: the words are placed"));
                let rows = place.lines();
                let left = rows.iter().map(|row| row.left).fold(f32::INFINITY, f32::min);
                let right = rows.iter().map(|row| row.right).fold(f32::NEG_INFINITY, f32::max);
                assert!((place.size() - laid.size).abs() < 0.001, "{said}: sized {} for {laid:?}", place.size());
                for (edge, typed, drawn) in [
                    ("top", rows[0].top, laid.top),
                    ("bottom", rows[rows.len() - 1].bottom, laid.bottom),
                    ("left", left, laid.left),
                    ("right", right, laid.right),
                ] {
                    assert!((typed - drawn).abs() < 0.01, "{said}: the {edge} is {typed}, drawn at {drawn}");
                }
            }
        }
    }

    /// A song's last slide as an audience screen draws it with the end of a song marked, the
    /// mark free to reach `floor`; what drawing it came to.
    fn drawn_with_mark(slide: &Slide, theme: &Theme, floor: Option<f32>) -> Painted {
        let slide = Slide { end_mark: floor, ..slide.clone() };
        draw_objects(&mut Scene::new(), &mut Fonts::new(), Affine::IDENTITY, &slide, theme, 0.0)
    }

    const FLOOR: f32 = SLIDE_HEIGHT * 0.97;

    #[test]
    fn the_mark_sits_half_a_line_under_the_lowest_words_at_80_percent() {
        let theme = Theme::builtin();
        // Lines enough that the words are fitted smaller than the box's own size.
        let words = "One\nTwo\nThree\nFour\nFive\nSix\nSeven\nEight";
        let drawn = drawn_with_mark(&slide(words, None), &theme, Some(FLOOR));
        let [(_, laid, _)] = drawn.words[..] else { panic!("one box of words: {:?}", drawn.words) };
        let nominal = theme.templates[0].boxes[0].size;
        assert!(laid.size < nominal, "fitted to {} from {nominal}", laid.size);
        let mark = drawn.end_mark.expect("room under the words");
        assert!((mark.size - 0.8 * laid.size).abs() < 0.01, "80% of the fitted size: {mark:?} under {laid:?}");
        assert!((mark.top - (laid.bottom + 0.5 * laid.size)).abs() < 0.01, "half a line under: {mark:?}, {laid:?}");
        let place = theme.templates[0].place_for(Some(&Role::primary()));
        assert!((mark.centre - (place.x + place.w / 2.0)).abs() < 0.01, "centred on the box: {mark:?} in {place:?}");
        assert_eq!(mark.centre, laid.centre);

        // Two languages, under the last words only: the look of the largest words, under the
        // lower block.
        let last = Theme { end_look: last_words_only(), ..theme.clone() };
        let drawn = drawn_with_mark(&slide("One\nTwo", Some("Uno\nDos")), &last, Some(FLOOR));
        let [(_, first, _), (_, second, _)] = drawn.words[..] else { panic!("two boxes: {:?}", drawn.words) };
        let (largest, lowest) = (first.size.max(second.size), first.bottom.max(second.bottom));
        assert!(first.size != second.size && first.bottom != second.bottom, "{first:?} {second:?}");
        let mark = drawn.end_mark.expect("room under the words");
        assert!((mark.size - 0.8 * largest).abs() < 0.01, "{mark:?}");
        assert!((mark.top - (lowest + 0.5 * largest)).abs() < 0.01, "{mark:?}");

        // A box of its own place: the mark is centred on that box, not on the slide.
        let mut aside = slide("One\nTwo", None);
        aside.objects[0].frame = Some(SlideRect { x: 100.0, y: 100.0, w: 800.0, h: 500.0 });
        let mark = drawn_with_mark(&aside, &theme, Some(FLOOR)).end_mark.expect("room");
        assert!((mark.centre - 500.0).abs() < 0.01, "{mark:?}");
    }

    #[test]
    fn the_mark_goes_under_the_songs_words_only_and_is_as_solid_as_they_are() {
        // One mark, under the last words only, as the mark always was.
        let theme = Theme { end_look: last_words_only(), ..Theme::builtin() };
        let song = slide("One\nTwo", Some("Uno\nDos"));
        let plain = drawn_with_mark(&song, &theme, Some(FLOOR)).end_mark.expect("room");
        assert_eq!(plain.opacity, 1.0);
        // A caption in a box of its own, lower than the words and larger than them: the mark
        // stays under the song's words, in their size.
        let mut footed = song.clone();
        let mut caption = Object::text(Role::primary(), "12:45");
        caption.role = None;
        caption.frame = Some(SlideRect { x: 60.0, y: 930.0, w: 600.0, h: 100.0 });
        if let Some(style) = caption.text_style_mut() {
            style.size = Some(200.0);
        }
        footed.objects.push(caption);
        let drawn = drawn_with_mark(&footed, &theme, Some(FLOOR));
        assert_eq!(drawn.words.len(), 2, "the song's two boxes: {:?}", drawn.words);
        assert_eq!(drawn.end_mark, Some(plain));
        // A slide of text boxes that are no song's words (a deck's) gets none.
        let mut deck = slide("Point one\nPoint two", None);
        deck.objects[0].role = None;
        deck.objects[0].frame = Some(SlideRect { x: 100.0, y: 100.0, w: 1700.0, h: 500.0 });
        let drawn = drawn_with_mark(&deck, &theme, Some(FLOOR));
        assert!(drawn.words.is_empty() && drawn.end_mark.is_none(), "{:?}", drawn.words);
        // Words drawn part solid: the mark no more solid than they are, where it was.
        let mut faint = song.clone();
        faint.objects[1].opacity = 0.4;
        let mark = drawn_with_mark(&faint, &theme, Some(FLOOR)).end_mark.expect("room");
        assert_eq!(mark, EndMark { opacity: 0.4, ..plain });
        faint.objects[0].opacity = 0.25;
        assert_eq!(drawn_with_mark(&faint, &theme, Some(FLOOR)).end_mark.map(|mark| mark.opacity), Some(0.25));
        // Under each language's words: each mark as solid as the words it is under.
        let each = drawn_with_mark(&faint, &Theme::builtin(), Some(FLOOR));
        let solid: Vec<(usize, f32)> = each.end_marks.iter().map(|(at, mark)| (*at, mark.opacity)).collect();
        assert_eq!(solid, [(1, 0.4), (0, 0.25)], "the translation's, lowest, first");
        // And a caption is no language: still the song's two marks.
        let each = drawn_with_mark(&footed, &Theme::builtin(), Some(FLOOR));
        assert_eq!(each.end_marks.iter().map(|(at, _)| *at).collect::<Vec<_>>(), [1, 0]);
    }

    #[test]
    fn the_words_keep_their_size_and_place_with_the_mark_on() {
        let theme = Theme::builtin();
        for words in ["One\nTwo", "One\nTwo\nThree\nFour\nFive\nSix\nSeven\nEight"] {
            for translation in [None, Some("Uno\nDos")] {
                let slide = slide(words, translation);
                let off = drawn_with_mark(&slide, &theme, None);
                let on = drawn_with_mark(&slide, &theme, Some(FLOOR));
                assert!(off.end_mark.is_none() && on.end_mark.is_some(), "{words:?}");
                assert!(!off.words.is_empty());
                assert_eq!(on.words, off.words, "{words:?}: the words' size and place");
                assert_eq!(on.overflow, off.overflow);
            }
        }
    }

    /// The built-in theme with its song words' box over most of the slide (60 to 1000 down it),
    /// as many churches set theirs, and the words fitted as `scaling` says.
    fn tall(scaling: Scaling) -> Theme {
        let mut theme = Theme::builtin();
        for template in &mut theme.templates {
            for look in &mut template.boxes {
                if look.role == Role::primary() {
                    look.rect = SlideRect { x: 80.0, y: 60.0, w: 1760.0, h: 940.0 };
                    look.scaling = scaling;
                }
            }
        }
        theme
    }

    /// A last slide of `n` written lines.
    fn lines(n: usize) -> String {
        (1..=n).map(|at| format!("Line {at} of the last verse sung")).collect::<Vec<_>>().join("\n")
    }

    /// The copyright line's top, the floor the app gives while that line shows.
    const OVER_THE_COPYRIGHT_LINE: f32 = 1020.0;

    #[test]
    fn the_mark_moves_down_as_far_as_the_floor_before_anything_is_made_smaller() {
        let theme = Theme::builtin();
        let short = slide("One\nTwo", None);
        let off = drawn_with_mark(&short, &theme, None);
        let (_, laid, _) = off.words[0];
        let size = 0.8 * laid.size;
        // Room for half a line's gap, to a hair: where it always was.
        let roomy = laid.bottom + 0.5 * laid.size + size;
        let mark = drawn_with_mark(&short, &theme, Some(roomy + 0.01)).end_mark.expect("room");
        assert!((mark.top - (laid.bottom + 0.5 * laid.size)).abs() < 0.01 && mark.size == size, "{mark:?}");
        // Less than that, down to a quarter line's gap: the mark moves up against the floor at
        // its own size, and the words stay as they are.
        for gap in [0.49, 0.4, 0.26] {
            let floor = laid.bottom + gap * laid.size + size;
            let on = drawn_with_mark(&short, &theme, Some(floor));
            let mark = on.end_mark.unwrap_or_else(|| panic!("a gap of {gap} of a line"));
            assert_eq!(on.words, off.words, "{gap}: the words are not touched");
            assert!(mark.size == size && (mark.top + mark.size - floor).abs() < 0.01, "{gap}: {mark:?} over {floor}");
        }
        // It may lie below the words' box, which is no limit to it: only the floor is.
        let mut boxed = slide("One\nTwo", None);
        boxed.objects[0].frame = Some(SlideRect { x: 60.0, y: 600.0, w: 1800.0, h: 260.0 });
        let on = drawn_with_mark(&boxed, &theme, Some(FLOOR));
        let (mark, (_, laid, _)) = (on.end_mark.expect("room under the box"), on.words[0]);
        assert!(mark.top + mark.size > 860.0, "{mark:?} ends under the box, which ends at 860");
        assert!((mark.top - (laid.bottom + 0.5 * laid.size)).abs() < 0.01, "{mark:?} under {laid:?}");
    }

    #[test]
    fn a_full_last_slide_makes_its_words_a_little_smaller_for_the_mark() {
        let usual = sp_model::EndLook::default();
        let theme = tall(Scaling::TextDown);
        for n in [7, 8, 10] {
            let song = slide(&lines(n), None);
            let off = drawn_with_mark(&song, &theme, None);
            let (_, before, _) = off.words[0];
            for floor in [FLOOR, OVER_THE_COPYRIGHT_LINE] {
                for place in [sp_model::EndPlace::Under, sp_model::EndPlace::Bottom] {
                    for mark in sp_model::EndMark::ALL {
                        for size in [40, 80, 160] {
                            let look = sp_model::EndLook { mark, size, place, ..usual };
                            let said = format!("{n} lines, floor {floor}, {look:?}");
                            let themed = Theme { end_look: look, ..theme.clone() };
                            let on = drawn_with_mark(&song, &themed, Some(floor));
                            let [(_, laid, _)] = on.words[..] else { panic!("{said}: one box of words") };
                            let drawn = on.end_mark.unwrap_or_else(|| panic!("{said}: no mark; words {laid:?}"));
                            // At the theme's own size beside the words as they came out.
                            let wanted = laid.size * f32::from(size) / 100.0;
                            assert!((drawn.size - wanted).abs() < 0.01, "{said}: {drawn:?} of words at {}", laid.size);
                            // On the screen, clear of the floor, and never over the words: a
                            // quarter of a line under them at the least.
                            assert!(drawn.top + drawn.size <= floor + 0.01, "{said}: {drawn:?} passes the floor");
                            assert!(drawn.top >= laid.bottom + 0.25 * laid.size - 0.01, "{said}: {drawn:?}, {laid:?}");
                            // The words are no bigger than without it, never under their
                            // least size, and still start no higher than their box.
                            let least = themed.templates[0].boxes[0].min_size;
                            assert!(laid.size <= before.size + 0.01 && laid.size >= least - 0.01, "{said}: {laid:?}");
                            assert!(laid.top >= 60.0 - 0.01 && !on.overflow, "{said}: {laid:?}");
                            // No smaller, and no higher, than they need be: the room left over
                            // is no more than one step of their size frees (4% of their block).
                            if laid != before {
                                let spare = floor - (laid.bottom + 0.25 * laid.size + drawn.size);
                                let step = 0.04 * (laid.bottom - laid.top) + 2.0;
                                assert!(
                                    (-0.01..step).contains(&spare),
                                    "{said}: {spare} to spare, a step frees {step}"
                                );
                            }
                            if place == sp_model::EndPlace::Bottom {
                                assert!((drawn.top + drawn.size - floor).abs() < 0.01, "{said}: {drawn:?}");
                            }
                        }
                    }
                }
            }
            // The usual mark on an 8-line slide: the words do get smaller, and not by much.
            if n == 8 {
                let on = drawn_with_mark(&song, &theme, Some(FLOOR));
                let (_, laid, _) = on.words[0];
                assert!(
                    laid.size < before.size && laid.size > 0.75 * before.size,
                    "{} from {}",
                    laid.size,
                    before.size
                );
            }
        }
        // A slide with room as it is keeps its words exactly, in the same theme.
        let roomy = slide(&lines(4), None);
        assert_eq!(drawn_with_mark(&roomy, &theme, Some(FLOOR)).words, drawn_with_mark(&roomy, &theme, None).words);
    }

    #[test]
    fn at_the_bottom_of_the_screen_the_mark_shows_wherever_it_clears_the_words() {
        // Seven lines in a tall box whose words keep their size: no room for the usual gap
        // under them, but the mark at the bottom is clear of them. It was left out.
        let theme = tall(Scaling::None);
        let low =
            Theme { end_look: sp_model::EndLook { place: sp_model::EndPlace::Bottom, ..Default::default() }, ..theme };
        let song = slide(&lines(4), None);
        let off = drawn_with_mark(&song, &low, None);
        let (_, laid, _) = off.words[0];
        let size = 0.8 * laid.size;
        let floor = laid.bottom + 0.3 * laid.size + size;
        let on = drawn_with_mark(&song, &low, Some(floor));
        let mark = on.end_mark.expect("the bottom clears the words");
        assert_eq!(on.words, off.words);
        assert!(mark.size == size && (mark.top + mark.size - floor).abs() < 0.01, "{mark:?}");
        assert!(mark.top >= laid.bottom + 0.25 * laid.size, "{mark:?} over {laid:?}");
    }

    /// The song's slide with its words' box drawn close round the words as `theme` lays them
    /// out: a box they fill, with no room to spare in it.
    fn hugged(song: &Slide, theme: &Theme) -> Slide {
        let (_, laid, _) = drawn_with_mark(song, theme, None).words[0];
        let mut hugged = song.clone();
        hugged.objects[0].frame =
            Some(SlideRect { x: 80.0, y: laid.top - 0.25, w: 1760.0, h: laid.bottom - laid.top + 0.5 });
        hugged
    }

    #[test]
    fn words_with_room_to_spare_in_their_box_move_up_in_it_at_their_size() {
        // Four lines, which keep their size, in the middle of a tall box: with the floor close
        // under them the box is taken shorter, and they sit higher in it, no smaller.
        for scaling in [Scaling::None, Scaling::TextDown] {
            let theme = tall(scaling);
            let song = slide(&lines(4), None);
            let off = drawn_with_mark(&song, &theme, None);
            let (_, laid, _) = off.words[0];
            let floor = laid.bottom + 0.25 * laid.size + 0.8 * laid.size - 40.0;
            let on = drawn_with_mark(&song, &theme, Some(floor));
            let (mark, (_, moved, _)) = (on.end_mark.unwrap_or_else(|| panic!("{scaling:?}")), on.words[0]);
            assert_eq!(moved.size, laid.size, "{scaling:?}: no smaller");
            assert!(moved.top < laid.top && moved.top >= 60.0, "{scaling:?}: higher, inside the box: {moved:?}");
            assert!((mark.size - 0.8 * laid.size).abs() < 0.01, "{scaling:?}: {mark:?}");
            assert!(mark.top + mark.size <= floor + 0.01 && mark.top >= moved.bottom + 0.25 * moved.size - 0.01);
            assert!(!on.overflow && take_end_mark_left_out().is_none());
        }
    }

    #[test]
    fn words_that_keep_their_size_get_a_smaller_mark_and_below_its_least_none() {
        // Words that fill their box and can't be made smaller: a theme that keeps their size,
        // one whose box grows round them, and words already at their least size.
        let mut at_least = tall(Scaling::TextDown);
        for template in &mut at_least.templates {
            for look in &mut template.boxes {
                look.min_size = look.size;
            }
        }
        for (said, theme) in [
            ("their size kept", tall(Scaling::None)),
            ("the box grows round them", tall(Scaling::ContainerUpOrDown)),
            ("at their least size", at_least),
        ] {
            let song = hugged(&slide(&lines(4), None), &theme);
            let off = drawn_with_mark(&song, &theme, None);
            let (_, laid, _) = off.words[0];
            let quarter = 0.25 * laid.size;
            // Room for the mark at 60% of the words' size, not at its own 80%: drawn at 60%,
            // against the floor, a quarter line under the words, which stay as they are.
            let floor = laid.bottom + quarter + 0.6 * laid.size;
            let on = drawn_with_mark(&song, &theme, Some(floor));
            let mark = on.end_mark.unwrap_or_else(|| panic!("{said}: a smaller mark"));
            assert_eq!(on.words, off.words, "{said}: the words keep their size and place");
            assert!((mark.size - 0.6 * laid.size).abs() < 0.01, "{said}: {mark:?}");
            assert!((mark.top - (laid.bottom + quarter)).abs() < 0.01, "{said}: {mark:?}");
            assert!(take_end_mark_left_out().is_none());
            // Down to 40% of the words' size, to a hair; less room than that, and it is left
            // out, and that is noted for the log.
            let least = laid.bottom + quarter + 0.4 * laid.size;
            let on = drawn_with_mark(&song, &theme, Some(least + 0.01));
            assert!(on.end_mark.is_some_and(|mark| (mark.size - 0.4 * laid.size).abs() < 0.02), "{said}");
            let on = drawn_with_mark(&song, &theme, Some(least - 0.01));
            assert_eq!((on.end_mark, &on.words), (None, &off.words), "{said}");
            assert_eq!(take_end_mark_left_out(), Some((song.id, MarkLeftOut::NoRoom)), "{said}: noted, of this slide");
            assert_eq!(take_end_mark_left_out(), None, "{said}: noted once");
            // Drawn again with room, before anyone asked: it has nothing to say any more.
            drawn_with_mark(&song, &theme, Some(least - 0.01));
            drawn_with_mark(&song, &theme, Some(FLOOR + 400.0));
            assert_eq!(take_end_mark_left_out(), None, "{said}: it fits after all");
            // A theme that asks for a mark of 40% keeps it at that where there is the room.
            let small = Theme { end_look: sp_model::EndLook { size: 40, ..Default::default() }, ..theme.clone() };
            let on = drawn_with_mark(&song, &small, Some(least + 0.01));
            assert!(on.end_mark.is_some_and(|mark| (mark.size - 0.4 * laid.size).abs() < 0.01), "{said}");
        }
    }

    #[test]
    fn a_small_cut_is_found_where_a_large_one_would_spill() {
        // Eight lines that fill a tall box, in a theme whose words may get only a little
        // smaller: one step of 4%, and not two. That step gives the mark its room; a box cut
        // by a quarter would need the words far smaller than they may be, and spill.
        let song = slide(&lines(8), None);
        let (_, before, _) = drawn_with_mark(&song, &tall(Scaling::TextDown), None).words[0];
        let mut theme = tall(Scaling::TextDown);
        for template in &mut theme.templates {
            for look in &mut template.boxes {
                look.min_size = before.size * 0.95;
            }
        }
        let on = drawn_with_mark(&song, &theme, Some(FLOOR));
        let (mark, (_, laid, _)) = (on.end_mark.expect("the mark"), on.words[0]);
        assert!((laid.size - 0.96 * before.size).abs() < 0.01, "one step smaller: {} from {}", laid.size, before.size);
        assert!((mark.size - 0.8 * laid.size).abs() < 0.01, "at its own size, not a smaller one: {mark:?}");
        assert!(!on.overflow && mark.top + mark.size <= FLOOR + 0.01);
        // Words with room to spare move up by just what is wanting, to a hair: no step of
        // sixteenths is taken where less does.
        let theme = tall(Scaling::None);
        let short = slide(&lines(4), None);
        let (_, before, _) = drawn_with_mark(&short, &theme, None).words[0];
        for wanting in [3.0, 17.0, 41.0, 90.0] {
            let floor = before.bottom + 0.25 * before.size + 0.8 * before.size - wanting;
            let on = drawn_with_mark(&short, &theme, Some(floor));
            let (mark, (_, laid, _)) = (on.end_mark.expect("the mark"), on.words[0]);
            let moved = before.bottom - laid.bottom;
            assert!(
                laid.size == before.size && moved >= wanting - 0.01 && moved < wanting + 1.0,
                "{wanting}: moved {moved}"
            );
            assert!((mark.size - 0.8 * laid.size).abs() < 0.01 && mark.top + mark.size <= floor + 0.01, "{mark:?}");
        }
    }

    #[test]
    fn how_the_words_make_room_is_worked_out_once_and_never_stale() {
        let theme = tall(Scaling::TextDown);
        let song = Slide { end_mark: Some(FLOOR), ..slide(&lines(8), None) };
        let mut fonts = Fonts::new();
        let draw = |fonts: &mut Fonts, slide: &Slide, theme: &Theme| {
            let painted = draw_objects(&mut Scene::new(), fonts, Affine::IDENTITY, slide, theme, 0.0);
            (painted.words, painted.end_mark)
        };
        // Drawn again, it comes to the same, with nothing fitted anew (no trial is left
        // switched on, and the answer is the remembered one).
        let first = draw(&mut fonts, &song, &theme);
        let rooms = fonts.mark_rooms_kept();
        assert_eq!(rooms, 1);
        for _ in 0..3 {
            assert_eq!(draw(&mut fonts, &song, &theme), first);
        }
        assert!(!fonts.trying && fonts.mark_rooms_kept() == rooms, "looked up, not worked out again");
        // Another floor, another size of mark, other words, another look: each its own answer,
        // the same as fonts that never drew anything give.
        let fresh = |slide: &Slide, theme: &Theme| draw(&mut Fonts::new(), slide, theme);
        let lower = Slide { end_mark: Some(OVER_THE_COPYRIGHT_LINE), ..song.clone() };
        let big = Theme { end_look: sp_model::EndLook { size: 160, ..Default::default() }, ..theme.clone() };
        let other = Slide { end_mark: Some(FLOOR), ..slide(&lines(10), None) };
        let fixed = tall(Scaling::None);
        for (slide, theme) in [(&lower, &theme), (&song, &big), (&other, &theme), (&song, &fixed), (&song, &theme)] {
            assert_eq!(draw(&mut fonts, slide, theme), fresh(slide, theme));
        }
        assert_ne!(draw(&mut fonts, &lower, &theme), first, "a lower floor is another answer");
        // Many themes and slides: the oldest answers are let go, and what is drawn is right.
        for n in 5..40 {
            let slide = Slide { end_mark: Some(FLOOR), ..slide(&lines(8 + n % 5), None) };
            let mut theme = tall(Scaling::TextDown);
            for template in &mut theme.templates {
                for look in &mut template.boxes {
                    look.rect.y += n as f32;
                }
            }
            assert_eq!(draw(&mut fonts, &slide, &theme), fresh(&slide, &theme), "theme {n}");
        }
        assert!(fonts.mark_rooms_kept() <= 16);
        assert_eq!(draw(&mut fonts, &song, &theme), first, "worked out again after it was let go");
    }

    /// How long drawing a steady last slide takes with the mark and without, the same slide
    /// drawn again and again as behind a playing video. Run by hand, with the optimiser:
    /// `cargo test --release -p sp-render --lib the_marks_cost -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement, not a check: it prints times"]
    fn the_marks_cost_on_a_steady_slide() {
        let two = "Light rises over the quiet hills\nAnd the morning sings again\nEvery field is bright with rain\nEvery road is new";
        let cases = [
            ("8 lines, tall box", slide(&lines(8), None), tall(Scaling::TextDown)),
            ("two languages, built-in", slide(two, Some(two)), Theme::builtin()),
            ("8 lines, built-in (room as it is)", slide(&lines(8), None), Theme::builtin()),
        ];
        for (name, song, theme) in cases {
            let mut fonts = Fonts::new();
            let mut time = |floor: Option<f32>| {
                let slide = Slide { end_mark: floor, ..song.clone() };
                for _ in 0..50 {
                    draw_objects(&mut Scene::new(), &mut fonts, Affine::IDENTITY, &slide, &theme, 0.0);
                }
                let started = std::time::Instant::now();
                for _ in 0..2000 {
                    draw_objects(&mut Scene::new(), &mut fonts, Affine::IDENTITY, &slide, &theme, 0.0);
                }
                started.elapsed().as_secs_f64() * 1000.0 / 2000.0
            };
            let (without, with) = (time(None), time(Some(OVER_THE_COPYRIGHT_LINE)));
            println!("{name}: {without:.3} ms without the mark, {with:.3} ms with it");
        }
    }

    #[test]
    fn the_built_in_theme_draws_every_last_slide_as_it_did() {
        let theme = Theme::builtin();
        for n in [2, 4, 6, 7, 8, 9, 10, 12] {
            for floor in [FLOOR, OVER_THE_COPYRIGHT_LINE] {
                let song = slide(&lines(n), None);
                let (off, on) = (drawn_with_mark(&song, &theme, None), drawn_with_mark(&song, &theme, Some(floor)));
                assert_eq!(on.words, off.words, "{n} lines: the words' size and place");
                let (mark, (_, laid, _)) = (on.end_mark.unwrap_or_else(|| panic!("{n} lines")), on.words[0]);
                assert!((mark.size - 0.8 * laid.size).abs() < 0.01, "{n} lines: {mark:?}");
                assert!((mark.top - (laid.bottom + 0.5 * laid.size)).abs() < 0.01, "{n} lines: {mark:?}");
            }
        }
    }

    /// The built-in theme with a look of its own for the end of a song's mark.
    fn themed(look: sp_model::EndLook) -> Theme {
        Theme { end_look: look, ..Theme::builtin() }
    }

    #[test]
    fn the_end_look_as_it_comes_draws_the_mark_as_it_always_was() {
        // A theme that never chose a look: three stars at 80%, half a line under the words, in
        // the words' own colour.
        let (theme, song) = (Theme::builtin(), slide("One\nTwo", None));
        assert!(theme.end_look.is_usual());
        let drawn = drawn_with_mark(&song, &theme, Some(FLOOR));
        let [(_, laid, _)] = drawn.words[..] else { panic!("one box of words") };
        let mark = drawn.end_mark.expect("room");
        assert!(
            (mark.size - 0.8 * laid.size).abs() < 0.01 && (mark.top - (laid.bottom + 0.5 * laid.size)).abs() < 0.01
        );
        assert_eq!(theme.end_look.mark.text(), "*\u{a0}\u{a0}\u{a0}\u{a0}*\u{a0}\u{a0}\u{a0}\u{a0}*");
        let words = theme.templates[0].boxes[0].clone();
        assert_eq!(end_mark_style(&words, mark.size, theme.end_look.colour).fill, words.fill);
    }

    #[test]
    fn end_look_each_mark_draws_at_the_themes_size_in_its_colour() {
        let song = slide("One\nTwo", None);
        let usual = sp_model::EndLook::default();
        let plain = build_scene(&mut Fonts::new(), Some(&song), &Theme::builtin(), 1920, 1080);
        let runs = |built: &Built| built.scene.encoding().resources.patches.len();
        for mark in sp_model::EndMark::ALL {
            let theme = themed(sp_model::EndLook { mark, ..usual });
            assert!(drawn_with_mark(&song, &theme, Some(FLOOR)).end_mark.is_some(), "{mark:?}");
            // Its three marks are in the scene: more is drawn than without it.
            let marked = Slide { end_mark: Some(FLOOR), ..song.clone() };
            let built = build_scene(&mut Fonts::new(), Some(&marked), &theme, 1920, 1080);
            assert!(runs(&built) > runs(&plain), "{mark:?}: {} and {}", runs(&built), runs(&plain));
        }
        // The size is the theme's share of the largest words' fitted size, from 40% to 160%.
        for size in [40, 80, 120, 160] {
            let drawn = drawn_with_mark(&song, &themed(sp_model::EndLook { size, ..usual }), Some(FLOOR));
            let [(_, laid, _)] = drawn.words[..] else { panic!("one box of words") };
            let mark = drawn.end_mark.unwrap_or_else(|| panic!("room at {size}%"));
            assert!((mark.size - laid.size * f32::from(size) / 100.0).abs() < 0.01, "{size}%: {mark:?}");
            // Under the words it starts where it always did, whatever its size.
            assert!((mark.top - (laid.bottom + 0.5 * laid.size)).abs() < 0.01, "{size}%: {mark:?}");
        }
        // Its colour is the words' unless the theme chose one; their face, outline and shadow
        // are the mark's either way.
        let words = BoxStyle { outline_width: 4.0, shadow: true, ..Theme::builtin().templates[0].boxes[0].clone() };
        let yellow = Rgba::rgb(0xff, 0xc4, 0x00);
        let (own, chosen) = (end_mark_style(&words, 50.0, None), end_mark_style(&words, 50.0, Some(yellow)));
        assert_eq!((own.fill, chosen.fill), (words.fill, yellow));
        for style in [&own, &chosen] {
            assert_eq!(
                (&style.font_family, style.outline_width, style.shadow, &style.shadow_look, style.size),
                (&words.font_family, 4.0, true, &words.shadow_look, 50.0)
            );
        }
    }

    #[test]
    fn end_look_at_the_bottom_the_mark_is_as_low_as_it_may_go_and_never_over_the_words() {
        let song = slide("One\nTwo", None);
        let usual = sp_model::EndLook::default();
        let low = themed(sp_model::EndLook { place: sp_model::EndPlace::Bottom, ..usual });
        // 3% above the slide's bottom: its one line ends there.
        let mark = drawn_with_mark(&song, &low, Some(FLOOR)).end_mark.expect("room");
        assert!((mark.top + mark.size - FLOOR).abs() < 0.01, "{mark:?}");
        // The copyright line showing: just over that, the floor the app gives then.
        let over_line = FLOOR - 120.0;
        let mark = drawn_with_mark(&song, &low, Some(over_line)).end_mark.expect("room");
        assert!((mark.top + mark.size - over_line).abs() < 0.01, "{mark:?}");
        // Centred on the words' box, as under them; the words are laid out the same.
        let under = drawn_with_mark(&song, &Theme::builtin(), Some(FLOOR));
        let bottom = drawn_with_mark(&song, &low, Some(FLOOR));
        assert_eq!(under.words, bottom.words, "the words keep their place");
        assert_eq!(under.end_mark.map(|mark| mark.centre), bottom.end_mark.map(|mark| mark.centre));
        // One rule for both places: with too little room under the words even for a quarter
        // line's gap, the words are made a little smaller, and the mark never lies over them.
        let [(_, laid, _)] = under.words[..] else { panic!("one box of words") };
        let tight = laid.bottom + 0.25 * laid.size + 0.8 * laid.size - 30.0;
        for theme in [&Theme::builtin(), &low] {
            let on = drawn_with_mark(&song, theme, Some(tight));
            let (mark, (_, smaller, _)) = (on.end_mark.expect("room made"), on.words[0]);
            // (Two lines in a box with room to spare: they move up in it, at their size.)
            assert!(smaller.size <= laid.size && smaller.bottom < laid.bottom, "{smaller:?} from {laid:?}");
            assert!((mark.size - 0.8 * smaller.size).abs() < 0.01, "{mark:?}");
            assert!(mark.top + mark.size <= tight + 0.01 && mark.top >= smaller.bottom + 0.25 * smaller.size - 0.01);
        }
    }

    #[test]
    fn the_mark_is_left_out_with_hidden_words_no_words_and_words_that_lie_elsewhere() {
        let theme = Theme::builtin();
        let song = slide("One\nTwo", None);
        assert!(drawn_with_mark(&song, &theme, Some(FLOOR)).end_mark.is_some());
        // Hide the Words: the mark goes with them.
        assert!(drawn_with_mark(&Slide { words_hidden: true, ..song.clone() }, &theme, Some(FLOOR)).end_mark.is_none());
        // A picture slide, or a box with no words in it.
        assert!(
            drawn_with_mark(&Slide::new(vec![Object::shape(Shape::Rectangle)]), &theme, Some(FLOOR)).end_mark.is_none()
        );
        assert!(drawn_with_mark(&slide("  ", None), &theme, Some(FLOOR)).end_mark.is_none());
        // Words that scroll, or in a box that is turned.
        let mut turned = song.clone();
        turned.objects[0].rotation = 90.0;
        assert!(drawn_with_mark(&turned, &theme, Some(FLOOR)).end_mark.is_none());
        let mut moving = song.clone();
        if let Some(style) = moving.objects[0].text_style_mut() {
            style.scroll = Some(sp_model::Scroll::Up);
        }
        assert!(drawn_with_mark(&moving, &theme, Some(FLOOR)).end_mark.is_none());
        // A build that has shown one paragraph of two: under that one.
        let mut building = song.clone();
        building.objects[0].shown_paragraphs = Some(vec![1.0, 0.0]);
        let whole = drawn_with_mark(&song, &theme, Some(FLOOR)).end_mark.expect("room");
        let part = drawn_with_mark(&building, &theme, Some(FLOOR)).end_mark.expect("room");
        assert!(part.top < whole.top, "{part:?} above {whole:?}");
        // The scene with the mark has more in it than the scene without, and builds whole.
        let plain = build_scene(&mut Fonts::new(), Some(&song), &theme, 1920, 1080);
        let marked =
            build_scene(&mut Fonts::new(), Some(&Slide { end_mark: Some(FLOOR), ..song.clone() }), &theme, 1920, 1080);
        let runs = |built: &Built| built.scene.encoding().resources.patches.len();
        assert!(runs(&marked) > runs(&plain), "{} and {}", runs(&marked), runs(&plain));
    }

    /// The usual look for the end of a song's mark, under the last words only.
    fn last_words_only() -> sp_model::EndLook {
        sp_model::EndLook { under: sp_model::EndUnder::LastWords, ..Default::default() }
    }

    /// What a scene draws, to compare two scenes: its paths and draw data, and its glyphs.
    fn drawn_scene(slide: &Slide, theme: &Theme) -> (Vec<u32>, Vec<u32>, String) {
        let built = build_scene(&mut Fonts::new(), Some(slide), theme, 1920, 1080);
        let encoding = built.scene.encoding();
        (encoding.path_data.clone(), encoding.draw_data.clone(), format!("{:?}", encoding.resources.glyphs))
    }

    /// The built-in theme with its two languages' boxes where `main` and `translation` say, the
    /// words fitted as `scaling` says and placed in their box as `valign` says.
    fn two_boxes(main: SlideRect, translation: SlideRect, scaling: Scaling, valign: VAlign) -> Theme {
        let mut theme = Theme::builtin();
        for template in &mut theme.templates {
            for look in &mut template.boxes {
                if look.role == Role::primary() {
                    look.rect = main;
                } else if look.role == Role::translation() {
                    look.rect = translation;
                } else {
                    continue;
                }
                look.scaling = scaling;
                look.valign = valign;
            }
        }
        theme
    }

    /// The main language's box right over the translation's, with no room between them.
    fn stacked_close(scaling: Scaling) -> Theme {
        two_boxes(
            SlideRect { x: 120.0, y: 170.0, w: 1680.0, h: 400.0 },
            SlideRect { x: 120.0, y: 575.0, w: 1680.0, h: 400.0 },
            scaling,
            VAlign::Top,
        )
    }

    /// The main language at the left, the translation at the right.
    fn side_by_side() -> Theme {
        two_boxes(
            SlideRect { x: 60.0, y: 140.0, w: 870.0, h: 760.0 },
            SlideRect { x: 990.0, y: 140.0, w: 870.0, h: 760.0 },
            Scaling::TextDown,
            VAlign::Middle,
        )
    }

    /// Where a drawn mark lies, in the look of the words of the object at `at` on `slide`:
    /// left, top, right and bottom.
    fn mark_rect(slide: &Slide, theme: &Theme, at: usize, mark: &EndMark) -> (f32, f32, f32, f32) {
        let template = theme.template_for(slide).expect("a template");
        let object = &slide.objects[at];
        let ObjectKind::Text { style, .. } = &object.kind else { panic!("words") };
        let look = template.text_style(object.role.as_ref(), style).expect("a look");
        let half = end_mark_width(&mut Fonts::new(), &look, mark.size, theme.end_look.mark) / 2.0;
        (mark.centre - half, mark.top, mark.centre + half, mark.top + mark.size)
    }

    #[test]
    fn a_slide_in_one_language_is_drawn_the_same_under_each_language_and_the_last_words() {
        // The last words only is the mark as it always was (one mark, under the lowest words):
        // a slide with no translation draws exactly that under each language's too, its words,
        // its mark and every part of the scene, whatever the theme, floor, place and size.
        let usual = sp_model::EndLook::default();
        let empty_translation = slide(&lines(3), Some("   "));
        for theme in [Theme::builtin(), tall(Scaling::TextDown), tall(Scaling::None), stacked_close(Scaling::TextDown)]
        {
            for song in
                [slide("One\nTwo", None), slide(&lines(8), None), slide(&lines(12), None), empty_translation.clone()]
            {
                for floor in [FLOOR, OVER_THE_COPYRIGHT_LINE, 700.0] {
                    for place in [sp_model::EndPlace::Under, sp_model::EndPlace::Bottom] {
                        for size in [40, 80, 160] {
                            let look = sp_model::EndLook { size, place, ..usual };
                            let each = Theme { end_look: look, ..theme.clone() };
                            let last = Theme {
                                end_look: sp_model::EndLook { under: sp_model::EndUnder::LastWords, ..look },
                                ..theme.clone()
                            };
                            let said = format!("{look:?} at {floor}");
                            let (a, b) = (
                                drawn_with_mark(&song, &each, Some(floor)),
                                drawn_with_mark(&song, &last, Some(floor)),
                            );
                            assert_eq!(
                                (&a.words, a.end_mark, &a.end_marks),
                                (&b.words, b.end_mark, &b.end_marks),
                                "{said}"
                            );
                            assert!(a.end_marks.len() <= 1, "{said}: one mark");
                            let marked = Slide { end_mark: Some(floor), ..song.clone() };
                            assert!(drawn_scene(&marked, &each) == drawn_scene(&marked, &last), "{said}: the scene");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn each_language_gets_a_mark_under_its_words_in_their_look_and_size() {
        // The built-in theme: the main language over the translation, with room under each.
        let theme = Theme::builtin();
        let song = slide("One\nTwo", Some("Uno\nDos"));
        let off = drawn_with_mark(&song, &theme, None);
        let on = drawn_with_mark(&song, &theme, Some(FLOOR));
        assert_eq!(on.words, off.words, "the words keep their size and place");
        assert!(!on.overflow);
        let [(lower_at, lower), (upper_at, upper)] = on.end_marks[..] else { panic!("two marks: {:?}", on.end_marks) };
        assert_eq!((lower_at, upper_at), (1, 0), "the translation's (the lowest words') first");
        assert_eq!(on.end_mark, Some(lower), "the one under the lowest words");
        let laid = |at: usize| on.words.iter().find(|(have, _, _)| *have == at).expect("its words").1;
        let template = theme.template_for(&song).expect("a template");
        for (at, mark) in [(lower_at, lower), (upper_at, upper)] {
            let words = laid(at);
            // At 80% of its own words' size, half a line of them under their last line, centred
            // on their box.
            assert!((mark.size - 0.8 * words.size).abs() < 0.01, "{at}: {mark:?} under {words:?}");
            assert!((mark.top - (words.bottom + 0.5 * words.size)).abs() < 0.01, "{at}: {mark:?} under {words:?}");
            assert_eq!(mark.centre, words.centre);
            // In its own words' look: the main language's white, the translation's warm grey.
            let object = &song.objects[at];
            let ObjectKind::Text { style, .. } = &object.kind else { panic!("words") };
            let look = template.text_style(object.role.as_ref(), style).expect("a look");
            assert_eq!(end_mark_style(&look, mark.size, None).fill, look.fill);
        }
        assert!(laid(0).size > laid(1).size, "two sizes of words, two sizes of mark");
        let fills: Vec<Rgba> = [0, 1]
            .map(|at| {
                let object = &song.objects[at];
                let ObjectKind::Text { style, .. } = &object.kind else { panic!("words") };
                template.text_style(object.role.as_ref(), style).expect("a look").fill
            })
            .to_vec();
        assert_eq!(fills, [Rgba::WHITE, Rgba::rgb(210, 206, 198)]);
        // The upper mark lies between the two languages, touching neither.
        let (_, top, _, bottom) = mark_rect(&song, &theme, 0, &upper);
        assert!(top >= laid(0).bottom + 0.25 * laid(0).size && bottom < laid(1).top, "{upper:?} between");
        // A colour of its own: both marks take it, in their own words' face and size.
        let yellow = Rgba::rgb(0xff, 0xc4, 0x00);
        let coloured = Theme { end_look: sp_model::EndLook { colour: Some(yellow), ..Default::default() }, ..theme };
        let painted = drawn_with_mark(&song, &coloured, Some(FLOOR));
        assert_eq!(painted.end_marks, on.end_marks, "the same marks in the same places");
        assert!(take_end_mark_left_out().is_none());
    }

    #[test]
    fn the_last_words_only_and_the_bottom_of_the_screen_have_one_mark_as_it_always_was() {
        let song = slide("One\nTwo", Some("Uno\nDos"));
        let largest_and_lowest = |painted: &Painted| {
            let largest =
                painted.words.iter().map(|(_, laid, _)| *laid).reduce(|a, b| if b.size > a.size { b } else { a });
            let lowest =
                painted.words.iter().map(|(_, laid, _)| *laid).reduce(|a, b| if b.bottom >= a.bottom { b } else { a });
            (largest.expect("words"), lowest.expect("words"))
        };
        // Under the last words only: one mark, at 80% of the largest words, under the lowest.
        let last = Theme { end_look: last_words_only(), ..Theme::builtin() };
        let on = drawn_with_mark(&song, &last, Some(FLOOR));
        let (largest, lowest) = largest_and_lowest(&on);
        let [(at, mark)] = on.end_marks[..] else { panic!("one mark: {:?}", on.end_marks) };
        assert_eq!((at, on.end_mark), (0, Some(mark)), "the main language's look, the largest");
        assert!(
            (mark.size - 0.8 * largest.size).abs() < 0.01
                && (mark.top - (lowest.bottom + 0.5 * largest.size)).abs() < 0.01
        );
        assert_eq!(mark.centre, lowest.centre);
        // At the bottom of the screen: one mark, whichever "under", the largest words' look.
        for under in [sp_model::EndUnder::EachLanguage, sp_model::EndUnder::LastWords] {
            let look = sp_model::EndLook { place: sp_model::EndPlace::Bottom, under, ..Default::default() };
            let low = Theme { end_look: look, ..Theme::builtin() };
            let on = drawn_with_mark(&song, &low, Some(FLOOR));
            let [(at, mark)] = on.end_marks[..] else { panic!("{under:?}: one mark: {:?}", on.end_marks) };
            assert_eq!(at, 0, "{under:?}");
            assert!((mark.top + mark.size - FLOOR).abs() < 0.01, "{under:?}: {mark:?}");
        }
    }

    #[test]
    fn stacked_close_the_upper_words_make_room_for_their_mark_and_the_lower_never_move() {
        // Four lines of the main language fill their box, which the translation's box is right
        // under: no room between them for the main language's mark as things are.
        let song = slide(&lines(4), Some("Uno\nDos"));
        let theme = stacked_close(Scaling::TextDown);
        let off = drawn_with_mark(&song, &theme, None);
        let (upper_off, lower_off) = (off.words[0].1, off.words[1].1);
        let wanted = upper_off.bottom + 0.25 * upper_off.size + 0.8 * upper_off.size;
        assert!(wanted > lower_off.top - 0.25 * upper_off.size, "no room as things are: {upper_off:?} {lower_off:?}");
        let on = drawn_with_mark(&song, &theme, Some(FLOOR));
        let (upper, lower) = (on.words[0].1, on.words[1].1);
        assert_eq!(lower, lower_off, "the translation never moves or shrinks for the mark over it");
        // The main language's words come out smaller, inside their box, and leave room: by
        // about a fifth, for the 1.3 lines of theirs the mark and its two gaps take.
        assert!(upper.size < upper_off.size && upper.size > 0.7 * upper_off.size, "{upper:?} from {upper_off:?}");
        assert!(upper.top >= 170.0 - 0.01 && upper.bottom <= upper_off.bottom && !on.overflow, "{upper:?}");
        let [(1, low_mark), (0, high_mark)] = on.end_marks[..] else { panic!("two marks: {:?}", on.end_marks) };
        assert!((high_mark.size - 0.8 * upper.size).abs() < 0.01, "at its own size: {high_mark:?}");
        let (_, top, _, bottom) = mark_rect(&song, &theme, 0, &high_mark);
        assert!(top >= upper.bottom + 0.25 * upper.size - 0.01, "{high_mark:?} under {upper:?}");
        assert!(bottom <= lower.top - 0.25 * upper.size + 0.01, "{high_mark:?} over {lower:?}");
        assert!((low_mark.top - (lower.bottom + 0.5 * lower.size)).abs() < 0.01, "{low_mark:?} under {lower:?}");
        assert!(take_end_mark_left_out().is_none());
        // Words that keep their size, in a box drawn close round them, with the translation's
        // first line `gap` lines of them under their last: the mark between is drawn smaller,
        // down to 40% of their size, against its floor a quarter line over the translation; with
        // less room it is left out, and that is noted. The translation and its mark are as they
        // were, and no words move.
        let song = slide("One\nTwo", Some("Uno\nDos"));
        let kept = stacked_close(Scaling::None);
        let off = drawn_with_mark(&song, &kept, None);
        let (main, translation) = (off.words[0].1, off.words[1].1);
        let below_its_box = translation.top - 575.0;
        for (gap, room) in [(1.1, Some(0.6)), (0.8, None)] {
            let mut close = kept.clone();
            for template in &mut close.templates {
                for look in &mut template.boxes {
                    if look.role == Role::primary() {
                        look.rect = SlideRect { y: main.top, h: main.bottom - main.top + 0.5, ..look.rect };
                    } else if look.role == Role::translation() {
                        look.rect.y = main.bottom + gap * main.size - below_its_box;
                    }
                }
            }
            let song = Slide { id: sp_model::Uuid::new_v4(), ..song.clone() };
            let off = drawn_with_mark(&song, &close, None);
            let on = drawn_with_mark(&song, &close, Some(FLOOR));
            let (upper, lower) = (on.words[0].1, on.words[1].1);
            assert_eq!(on.words, off.words, "{gap}: no words move");
            assert!((lower.top - (upper.bottom + gap * upper.size)).abs() < 0.01, "{gap}: {upper:?} {lower:?}");
            assert_eq!(on.end_marks[0].0, 1, "{gap}: the translation's mark");
            assert!((on.end_marks[0].1.top - (lower.bottom + 0.5 * lower.size)).abs() < 0.01, "{gap}");
            match (room, &on.end_marks[1..]) {
                (Some(room), [(0, mark)]) => {
                    assert!((mark.size - room * upper.size).abs() < 0.01, "{gap}: {mark:?}");
                    assert!((mark.top - (upper.bottom + 0.25 * upper.size)).abs() < 0.01, "{gap}: {mark:?}");
                    let (_, _, _, bottom) = mark_rect(&song, &close, 0, mark);
                    assert!(bottom <= lower.top - 0.25 * upper.size + 0.01, "{gap}: {mark:?}");
                    assert!(take_end_mark_left_out().is_none(), "{gap}");
                }
                (None, []) => {
                    assert_eq!(
                        take_end_mark_left_out(),
                        Some((song.id, MarkLeftOut::NoRoom)),
                        "{gap}: noted, of this slide"
                    );
                }
                (_, marks) => panic!("{gap}: {marks:?}"),
            }
        }
    }

    #[test]
    fn side_by_side_each_column_has_its_mark_under_it_against_the_slides_floor() {
        // Two lines of the main language at the left, six of the translation at the right: the
        // short column's mark is under its own words, not held up by the long column beside it.
        let song = slide("One\nTwo", Some(&lines(6)));
        let theme = side_by_side();
        let off = drawn_with_mark(&song, &theme, None);
        let on = drawn_with_mark(&song, &theme, Some(FLOOR));
        assert_eq!(on.words, off.words);
        let (left, right) = (on.words[0].1, on.words[1].1);
        assert!(left.bottom < right.bottom && left.right < right.left, "{left:?} beside {right:?}");
        let [(1, right_mark), (0, left_mark)] = on.end_marks[..] else { panic!("two marks: {:?}", on.end_marks) };
        for (at, mark, words) in [(0, left_mark, left), (1, right_mark, right)] {
            assert_eq!(mark.centre, words.centre, "{at}: under its own column");
            assert!((mark.size - 0.8 * words.size).abs() < 0.01, "{at}: {mark:?}");
            assert!((mark.top - (words.bottom + 0.5 * words.size)).abs() < 0.01, "{at}: {mark:?} under {words:?}");
        }
        // Neither lies over the other column's words.
        let (from, _, to, _) = mark_rect(&song, &theme, 0, &left_mark);
        assert!(to < right.left && from > 60.0, "{left_mark:?} beside {right:?}");
        let (from, _, _, _) = mark_rect(&song, &theme, 1, &right_mark);
        assert!(from > left.right, "{right_mark:?}");
    }

    #[test]
    fn words_with_the_other_languages_beside_them_and_reaching_lower_get_no_mark_over_those() {
        // Both boxes across the slide: the main language's two lines at its top, the
        // translation's eight down the middle of its own, beside them and reaching lower. A mark
        // under the main language would lie over the translation: it is left out, and noted.
        let theme = two_boxes(
            SlideRect { x: 120.0, y: 200.0, w: 1680.0, h: 700.0 },
            SlideRect { x: 120.0, y: 100.0, w: 1680.0, h: 860.0 },
            Scaling::TextDown,
            VAlign::Top,
        );
        let mut theme = theme;
        for template in &mut theme.templates {
            for look in &mut template.boxes {
                if look.role == Role::translation() {
                    look.valign = VAlign::Middle;
                }
            }
        }
        let song = slide("One\nTwo", Some(&lines(8)));
        let off = drawn_with_mark(&song, &theme, None);
        let (main, translation) = (off.words[0].1, off.words[1].1);
        assert!(translation.top < main.bottom && translation.bottom > main.bottom, "{main:?} {translation:?}");
        let on = drawn_with_mark(&song, &theme, Some(FLOOR));
        assert_eq!(on.words, off.words, "nothing moves");
        assert_eq!(on.end_marks.iter().map(|(at, _)| *at).collect::<Vec<_>>(), [1], "the translation's only");
        assert_eq!(take_end_mark_left_out(), Some((song.id, MarkLeftOut::OverTheOtherLanguage)), "on purpose");
    }

    #[test]
    fn no_mark_lies_over_words_past_its_floor_and_words_never_grow_or_move_down() {
        let layouts = [
            ("built-in", Theme::builtin()),
            ("stacked close", stacked_close(Scaling::TextDown)),
            ("stacked close, kept size", stacked_close(Scaling::None)),
            ("side by side", side_by_side()),
            ("tall over built-in translation", tall(Scaling::TextDown)),
        ];
        let usual = sp_model::EndLook::default();
        for (name, theme) in layouts {
            for (main_lines, translation_lines) in [(2, 2), (4, 2), (6, 4), (8, 3), (2, 8)] {
                let song = slide(&lines(main_lines), Some(&lines(translation_lines)));
                let off = drawn_with_mark(&song, &theme, None);
                for floor in [FLOOR, OVER_THE_COPYRIGHT_LINE] {
                    for mark in [sp_model::EndMark::Star, sp_model::EndMark::Square] {
                        for size in [40, 80, 160] {
                            let look = sp_model::EndLook { mark, size, ..usual };
                            let themed = Theme { end_look: look, ..theme.clone() };
                            let said =
                                format!("{name}, {main_lines}+{translation_lines} lines, floor {floor}, {look:?}");
                            let on = drawn_with_mark(&song, &themed, Some(floor));
                            assert!(!on.overflow || off.overflow, "{said}: nothing new spills");
                            for ((at, now, _), (_, was, _)) in on.words.iter().zip(&off.words) {
                                assert!(now.size <= was.size + 0.01 && now.bottom <= was.bottom + 0.01, "{said}: {at}");
                            }
                            for (at, drawn) in &on.end_marks {
                                let (left, top, right, bottom) = mark_rect(&song, &themed, *at, drawn);
                                assert!(bottom <= floor + 0.01, "{said}: {drawn:?} passes the floor");
                                for (other, words, _) in &on.words {
                                    let clear = right <= words.left
                                        || left >= words.right
                                        || bottom <= words.top
                                        || top >= words.bottom;
                                    assert!(
                                        clear,
                                        "{said}: the mark of {at} {drawn:?} over the words of {other} {words:?}"
                                    );
                                }
                            }
                            let _ = take_end_mark_left_out();
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn where_the_marks_go_is_worked_out_once_and_never_stale() {
        let theme = stacked_close(Scaling::TextDown);
        let song = Slide { end_mark: Some(FLOOR), ..slide(&lines(4), Some("Uno\nDos")) };
        let mut fonts = Fonts::new();
        let draw = |fonts: &mut Fonts, slide: &Slide, theme: &Theme| {
            let painted = draw_objects(&mut Scene::new(), fonts, Affine::IDENTITY, slide, theme, 0.0);
            (painted.words, painted.end_marks)
        };
        let first = draw(&mut fonts, &song, &theme);
        assert_eq!((first.1.len(), fonts.mark_rooms_kept()), (2, 1));
        for _ in 0..3 {
            assert_eq!(draw(&mut fonts, &song, &theme), first);
        }
        assert!(!fonts.trying && fonts.mark_rooms_kept() == 1, "looked up, not worked out again");
        // The mark's colour moves nothing: the same plan serves it.
        let yellow = Rgba::rgb(0xff, 0xc4, 0x00);
        let coloured =
            Theme { end_look: sp_model::EndLook { colour: Some(yellow), ..Default::default() }, ..theme.clone() };
        assert_eq!(draw(&mut fonts, &song, &coloured), first);
        assert_eq!(fonts.mark_rooms_kept(), 1);
        // The setting, another mark, another place, a lower translation (another floor for the
        // mark over it), other words: each its own answer, the same as new fonts give.
        let fresh = |slide: &Slide, theme: &Theme| draw(&mut Fonts::new(), slide, theme);
        let last = Theme { end_look: last_words_only(), ..theme.clone() };
        let squares = Theme {
            end_look: sp_model::EndLook { mark: sp_model::EndMark::Square, ..Default::default() },
            ..theme.clone()
        };
        let bottom = Theme {
            end_look: sp_model::EndLook { place: sp_model::EndPlace::Bottom, ..Default::default() },
            ..theme.clone()
        };
        let mut lower = theme.clone();
        for template in &mut lower.templates {
            for look in &mut template.boxes {
                if look.role == Role::translation() {
                    look.rect.y += 30.0;
                }
            }
        }
        let other = Slide { end_mark: Some(FLOOR), ..slide(&lines(5), Some("Uno\nDos")) };
        for (slide, theme) in
            [(&song, &last), (&song, &squares), (&song, &bottom), (&song, &lower), (&other, &theme), (&song, &theme)]
        {
            assert_eq!(draw(&mut fonts, slide, theme), fresh(slide, theme));
        }
        assert_ne!(draw(&mut fonts, &song, &last).1, first.1, "the last words only is another answer");
        // Two slides alike but for which language a box holds (a template with no box for the
        // translation draws it in the main language's look): each its own answer.
        let mut one = theme.clone();
        for template in &mut one.templates {
            template.boxes.retain(|look| look.role != Role::translation());
        }
        let mut two_languages = song.clone();
        for (object, y) in two_languages.objects.iter_mut().zip([170.0, 600.0]) {
            object.frame = Some(SlideRect { x: 120.0, y, w: 1680.0, h: 400.0 });
        }
        let mut one_language = two_languages.clone();
        one_language.objects[1].role = Some(Role::primary());
        let (two, single) = (draw(&mut fonts, &two_languages, &one), draw(&mut fonts, &one_language, &one));
        assert_eq!((two.1.len(), single.1.len()), (2, 1), "{two:?} {single:?}");
        assert_eq!(single, fresh(&one_language, &one));
        assert_ne!(draw(&mut fonts, &song, &lower).0[0], first.0[0], "a lower translation: less room made");
    }

    /// The built-in theme with its main language's box in the translation's look (64 high,
    /// warm grey), at the box 120, 560, 1680 by 450, its words at its bottom.
    fn low_translation_look() -> Theme {
        let mut theme = Theme::builtin();
        let look = theme.templates[0].style_for(&Role::translation()).cloned().expect("the translation's look");
        for template in &mut theme.templates {
            for main in template.boxes.iter_mut().filter(|style| style.role == Role::primary()) {
                *main = BoxStyle {
                    role: Role::primary(),
                    rect: SlideRect { x: 120.0, y: 560.0, w: 1680.0, h: 450.0 },
                    valign: VAlign::Bottom,
                    ..look.clone()
                };
            }
        }
        theme
    }

    #[test]
    fn words_that_make_room_for_the_mark_always_get_it() {
        // At 40%, whether the mark fitted and where it went were worked out by sums that round
        // apart: the words moved up to make room for it, and then no mark was drawn (and it was
        // logged as left out). Two lines at the foot of their box, the floor close under them.
        let forty = sp_model::EndLook { size: 40, ..Default::default() };
        let theme = Theme { end_look: forty, ..low_translation_look() };
        let song = slide("Uno\nDos", None);
        let (_, before, _) = drawn_with_mark(&song, &theme, None).words[0];
        assert!((before.bottom - 1010.0).abs() < 0.5, "{before:?}");
        for floor in [1047.6, 1020.0] {
            let on = drawn_with_mark(&song, &theme, Some(floor));
            let (_, laid, _) = on.words[0];
            assert!(laid.bottom < before.bottom, "{floor}: the words make room: {laid:?}");
            let mark = on.end_mark.unwrap_or_else(|| panic!("{floor}: the words moved up and no mark: {laid:?}"));
            assert!((mark.size - 0.4 * laid.size).abs() < 0.01 && mark.top + mark.size <= floor + 0.01, "{mark:?}");
            assert_eq!(take_end_mark_left_out(), None, "{floor}");
        }
        // The same over many floors and sizes, in one language and two: words that move for a
        // mark, or come out smaller, always have it.
        let mut cases: Vec<(Slide, Theme, f32)> = Vec::new();
        for step in 0..48 {
            let floor = 1000.0 + step as f32 * 1.03;
            cases.push((song.clone(), low_translation_look(), floor));
            cases.push((slide(&lines(8), Some(&lines(3))), tall(Scaling::TextDown), floor));
            // The translation a little lower each time under a main language's full box: the
            // floor of the mark between the two moves by as much.
            let mut lower = stacked_close(Scaling::TextDown);
            for template in &mut lower.templates {
                for look in template.boxes.iter_mut().filter(|style| style.role == Role::translation()) {
                    look.rect.y += step as f32 * 1.03;
                }
            }
            cases.push((slide(&lines(4), Some("Uno\nDos")), lower, FLOOR));
        }
        for (song, theme, floor) in cases {
            let off = drawn_with_mark(&song, &theme, None);
            for size in [40, 50, 80] {
                let themed = Theme { end_look: sp_model::EndLook { size, ..Default::default() }, ..theme.clone() };
                let on = drawn_with_mark(&song, &themed, Some(floor));
                for ((at, now, _), (_, was, _)) in on.words.iter().zip(&off.words) {
                    if now == was {
                        continue;
                    }
                    let theirs =
                        on.end_marks.iter().any(|(under, _)| main_words(&song, *under) == main_words(&song, *at));
                    assert!(theirs, "{size}% at {floor}: the words of {at} moved ({was:?} to {now:?}) and got no mark");
                }
                let _ = take_end_mark_left_out();
            }
        }
    }

    /// A rounded rectangle with its corner set to 0 is the plain rectangle's four straight
    /// sides; with none set it has the corner it always had, 12% of its shorter side; set
    /// rounder, the corner is that share of the shorter side at any size, to ends fully round.
    #[test]
    fn a_rounded_rectangle_is_drawn_with_the_corner_it_sets() {
        use vello::kurbo::PathEl;
        let rect = SlideRect { x: 100.0, y: 200.0, w: 400.0, h: 300.0 };
        let bounds = Rect::new(100.0, 200.0, 500.0, 500.0);
        let sharp = shape_path(Shape::RoundedRect, Some(0.0), rect);
        assert!(
            sharp.elements().iter().all(|el| matches!(el, PathEl::MoveTo(_) | PathEl::LineTo(_) | PathEl::ClosePath))
        );
        assert_eq!(sharp.bounding_box(), bounds);
        assert!((sharp.area().abs() - 400.0 * 300.0).abs() < 1e-6, "{}", sharp.area());
        // What it always was, to the last bit.
        let usual = shape_path(Shape::RoundedRect, None, rect);
        assert_eq!(usual.elements(), RoundedRect::from_rect(bounds, 300.0 * 0.12).to_path(0.1).elements());
        // The very corner is inside the sharp one alone; the middle of a side is inside all.
        let corner = vello::kurbo::Point::new(102.0, 202.0);
        let half = shape_path(Shape::RoundedRect, Some(0.5), rect);
        assert!(sharp.contains(corner) && !usual.contains(corner) && !half.contains(corner));
        for path in [&sharp, &usual, &half] {
            assert!(path.contains(vello::kurbo::Point::new(300.0, 201.0)));
        }
        // Fully round: the short ends are half circles, so the middle of one is its outermost point.
        assert!(half.contains(vello::kurbo::Point::new(101.0, 350.0)));
        assert!(!half.contains(vello::kurbo::Point::new(110.0, 215.0)));
        // A share of the shorter side: twice the size, twice the corner.
        let twice = shape_path(Shape::RoundedRect, Some(0.25), SlideRect { x: 0.0, y: 0.0, w: 800.0, h: 600.0 });
        let once = shape_path(Shape::RoundedRect, Some(0.25), SlideRect { x: 0.0, y: 0.0, w: 400.0, h: 300.0 });
        assert_eq!(twice.elements(), RoundedRect::new(0.0, 0.0, 800.0, 600.0, 150.0).to_path(0.1).elements());
        assert_eq!(once.elements(), RoundedRect::new(0.0, 0.0, 400.0, 300.0, 75.0).to_path(0.1).elements());
        // Past its range it is held there, and a plain rectangle takes no corner.
        assert_eq!(shape_path(Shape::RoundedRect, Some(4.0), rect).elements(), half.elements());
        assert_eq!(shape_path(Shape::Rectangle, Some(0.4), rect).bounding_box(), bounds);
        assert!((shape_path(Shape::Rectangle, Some(0.4), rect).area().abs() - 120_000.0).abs() < 1e-6);
    }

    #[test]
    fn every_shape_is_drawn_inside_its_place() {
        for shape in Shape::ALL {
            let rect = SlideRect { x: 100.0, y: 200.0, w: 400.0, h: 300.0 };
            let bounds = shape_path(shape, None, rect).bounding_box();
            assert!(bounds.width() > 300.0 && bounds.height() > 200.0, "{shape:?} is too small: {bounds:?}");
            assert!(bounds.x0 >= 99.9 && bounds.y0 >= 199.9 && bounds.x1 <= 500.1 && bounds.y1 <= 500.1, "{shape:?}");
        }
        // A slide with a shape and a stroked text box builds.
        let mut boxed = Object::text(Role::primary(), "Words");
        boxed.stroke = Some(sp_model::StrokeLook { width: 6.0, color: Rgba::WHITE });
        let mut star = Object::shape(Shape::Star);
        star.shadow = Some(sp_model::Shadow::default());
        star.flip_h = true;
        let slide = Slide::new(vec![star, boxed]);
        assert!(!build_scene(&mut Fonts::new(), Some(&slide), &Theme::builtin(), 1920, 1080).overflow);
    }

    /// A 1920 by 1080 slide with a shape of this outline, 600 by 400 at (100, 100), painted on
    /// black by the processor's painter.
    fn painted_outline(paths: Vec<OutlinePath>, change: impl Fn(&mut Object)) -> impl Fn(u32, u32) -> [u8; 3] {
        let mut object = Object::shape(Shape::Rectangle);
        object.frame = Some(SlideRect { x: 100.0, y: 100.0, w: 600.0, h: 400.0 });
        object.fill = Some(Rgba::rgb(200, 100, 50));
        object.outline = sp_model::Outline::new(paths);
        assert!(object.outline.is_some());
        change(&mut object);
        let scene =
            build_scene(&mut Fonts::new(), Some(&Slide::new(vec![object])), &Theme::builtin(), 1920, 1080).scene;
        let pixels = crate::ProcessorPainter::new().paint(&scene, 1920, 1080, false, &[]).expect("painted").to_vec();
        move |x, y| {
            let at = ((y * 1920 + x) * 4) as usize;
            [pixels[at], pixels[at + 1], pixels[at + 2]]
        }
    }

    fn square(from: f32, to: f32, fill: PathFill, line: bool) -> OutlinePath {
        use OutlineStep::{Close, Line, Move};
        let steps = vec![Move([from, from]), Line([to, from]), Line([to, to]), Line([from, to]), Close];
        OutlinePath { steps, fill, line }
    }

    #[test]
    fn a_shape_is_drawn_with_its_own_outline() {
        use OutlineStep::{Close, Curve, Line, Move};
        const BLACK: [u8; 3] = [0, 0, 0];
        // A triangle whose point lies outside its box, not the rectangle an older version draws.
        let steps = vec![Move([0.0, 0.0]), Line([1.5, 0.5]), Line([0.0, 1.0]), Close];
        let at = painted_outline(vec![OutlinePath { steps, fill: PathFill::Own, line: true }], |_| {});
        assert_eq!(at(150, 300), [200, 100, 50]);
        assert_eq!(at(900, 300), [200, 100, 50], "past the box");
        assert_eq!(at(690, 110), BLACK, "the box's corner");
        // A curve bulging down out of the box's top edge.
        let steps = vec![Move([0.0, 0.0]), Curve([0.0, 1.0], [1.0, 1.0], [1.0, 0.0])];
        let at = painted_outline(vec![OutlinePath { steps, fill: PathFill::Own, line: true }], |_| {});
        assert_eq!((at(400, 380), at(400, 420), at(110, 390)), ([200, 100, 50], BLACK, BLACK));
        // Turned over, it goes the other way.
        let steps = vec![Move([0.0, 0.0]), Line([1.0, 0.0]), Line([0.0, 1.0]), Close];
        let half = || vec![OutlinePath { steps: steps.clone(), fill: PathFill::Own, line: true }];
        let (as_is, flipped) =
            (painted_outline(half(), |_| {}), painted_outline(half(), |object| object.flip_h = true));
        assert_eq!((as_is(120, 120), as_is(680, 480)), ([200, 100, 50], BLACK));
        assert_eq!((flipped(680, 120), flipped(120, 480)), ([200, 100, 50], BLACK));
    }

    #[test]
    fn an_object_cut_at_an_edge_shows_only_within_it() {
        let edge = SlideRect { x: 240.0, y: 0.0, w: 1440.0, h: 1080.0 };
        let whole = || vec![square(0.0, 1.0, PathFill::Own, false)];
        let cut = |object: &mut Object| {
            object.opacity = 0.5;
            object.cut = object.frame.map(|placed| sp_model::Cut { edge, placed });
        };
        let at = painted_outline(whole(), cut);
        assert_eq!(at(236, 300), [0; 3], "beside the slide it came from");
        assert_ne!((at(244, 300), at(690, 300)), ([0; 3], [0; 3]));
        let moved = painted_outline(whole(), |object| {
            cut(object);
            object.frame = object.frame.map(|frame| SlideRect { x: 90.0, ..frame });
        });
        assert_ne!(moved(120, 300), [0; 3], "moved by somebody it shows whole");
    }

    #[test]
    fn each_path_of_an_outline_has_its_own_fill_and_line() {
        let line = |object: &mut Object| {
            object.stroke = Some(sp_model::StrokeLook { width: 20.0, color: Rgba::rgb(0, 0, 255) });
        };
        let paths = vec![square(0.0, 1.0, PathFill::Own, false), square(0.25, 0.75, PathFill::Darker, true)];
        let at = painted_outline(paths, line);
        assert_eq!(at(150, 300), [200, 100, 50], "the first as the object");
        assert_eq!(at(100, 300), [200, 100, 50], "and without a line");
        assert_eq!(at(400, 300), [120, 60, 30], "the second darker");
        assert_eq!(at(250, 300), [0, 0, 255], "with one");
        let at = painted_outline(vec![square(0.0, 1.0, PathFill::None, true)], line);
        assert_eq!((at(400, 300), at(100, 300)), ([0, 0, 0], [0, 0, 255]), "a line only");
        let at = painted_outline(vec![square(0.0, 1.0, PathFill::Lighter, false)], line);
        assert_eq!(at(400, 300), [222, 162, 132]);
    }

    #[test]
    fn a_piece_inside_another_is_a_hole_whichever_way_it_runs() {
        for turned in [false, true] {
            let (mut outer, inner) = (square(0.0, 1.0, PathFill::Own, true), square(0.25, 0.75, PathFill::Own, true));
            let mut corners = inner.steps[..4]
                .iter()
                .map(|step| match *step {
                    OutlineStep::Move(at) | OutlineStep::Line(at) => at,
                    _ => unreachable!(),
                })
                .collect::<Vec<_>>();
            if turned {
                corners.reverse();
            }
            outer.steps.push(OutlineStep::Move(corners[0]));
            outer.steps.extend(corners[1..].iter().map(|&at| OutlineStep::Line(at)));
            outer.steps.push(OutlineStep::Close);
            let at = painted_outline(vec![outer], |_| {});
            assert_eq!((at(150, 300), at(400, 300)), ([200, 100, 50], [0, 0, 0]), "turned: {turned}");
        }
    }

    #[test]
    fn a_line_is_broken_into_dashes_and_ends_in_an_arrow() {
        use sp_model::{LineEnd, LineEndForm, LineLook};
        const BLUE: [u8; 3] = [0, 0, 255];
        // Straight across from (100, 300) to (700, 300), 20 wide.
        let drawn = |look: LineLook| {
            let steps = vec![OutlineStep::Move([0.0, 0.5]), OutlineStep::Line([1.0, 0.5])];
            painted_outline(vec![OutlinePath { steps, fill: PathFill::None, line: true }], move |object| {
                object.stroke = Some(sp_model::StrokeLook { width: 20.0, color: Rgba::rgb(0, 0, 255) });
                object.outline = object.outline.take().map(|outline| outline.with_look(look.clone()));
            })
        };
        let at = drawn(LineLook { dashes: vec![4.0, 3.0], ..LineLook::default() });
        assert_eq!(
            [at(110, 300), at(175, 300), at(185, 300), at(235, 300), at(245, 300)],
            [BLUE, BLUE, [0; 3], [0; 3], BLUE]
        );
        let arrow = |form| Some(LineEnd { form, width: 5.0, length: 5.0 });
        let at = drawn(LineLook { end: arrow(LineEndForm::Triangle), ..LineLook::default() });
        assert_eq!((at(605, 340), at(605, 260)), (BLUE, BLUE), "as wide as it says at its back");
        assert_eq!(
            (at(690, 308), at(595, 340), at(705, 300)),
            ([0; 3], [0; 3], [0; 3]),
            "to a point at the line's end"
        );
        assert_eq!((at(105, 300), at(105, 340)), (BLUE, [0; 3]), "none where it starts");
        let at = drawn(LineLook { start: arrow(LineEndForm::Round), ..LineLook::default() });
        assert_eq!((at(100, 345), at(55, 300), at(140, 340)), (BLUE, BLUE, [0; 3]));
        // Every form at both ends, on lines shorter than it and on curves, straight or bent back.
        for form in
            [LineEndForm::Triangle, LineEndForm::Barbed, LineEndForm::Open, LineEndForm::Diamond, LineEndForm::Round]
        {
            for steps in [
                vec![OutlineStep::Move([0.0, 0.5]), OutlineStep::Line([0.001, 0.5])],
                vec![OutlineStep::Move([0.0, 0.5]), OutlineStep::Line([0.0, 0.5])],
                vec![OutlineStep::Move([0.0, 0.0]), OutlineStep::Curve([0.0, 0.0], [0.0, 0.0], [0.0, 0.0])],
                vec![OutlineStep::Move([0.0, 0.0]), OutlineStep::Curve([1.0, 0.0], [0.0, 1.0], [1.0, 1.0])],
                vec![
                    OutlineStep::Move([0.0, 0.0]),
                    OutlineStep::Line([0.5, 0.0]),
                    OutlineStep::Move([0.0, 1.0]),
                    OutlineStep::Line([0.5, 1.0]),
                ],
            ] {
                drop(painted_outline(vec![OutlinePath { steps, fill: PathFill::None, line: true }], |object| {
                    object.stroke = Some(sp_model::StrokeLook { width: 6.0, color: Rgba::WHITE });
                    object.shadow = Some(sp_model::Shadow::default());
                    let look =
                        LineLook { dashes: vec![1.0, 1.0], start: arrow(form), end: arrow(form), ..Default::default() };
                    object.outline = object.outline.take().map(|outline| outline.with_look(look));
                }));
            }
        }
    }

    /// The line round a plain shape: dashed, sharp or round at its corners, and running from one
    /// colour to another; without a look, as ever.
    #[test]
    fn the_line_round_a_plain_shape_is_drawn_as_its_look_says() {
        use sp_model::{Gradient, GradientKind, LineJoin, LineLook};
        const BLUE: [u8; 3] = [0, 0, 255];
        // Its corners at (100, 100) and (700, 500), the line 20 wide.
        let drawn = |look: LineLook| {
            painted_outline(vec![square(0.0, 1.0, PathFill::Own, true)], move |object| {
                (object.fill, object.outline) = (None, None);
                object.stroke = Some(sp_model::StrokeLook { width: 20.0, color: Rgba::rgb(0, 0, 255) });
                object.set_line_look(look.clone());
            })
        };
        let at = drawn(LineLook::default());
        assert_eq!((at(185, 100), at(300, 100), at(91, 91)), (BLUE, BLUE, [0; 3]));
        let at = drawn(LineLook { dashes: vec![4.0, 3.0], ..LineLook::default() });
        assert_eq!((at(150, 100), at(200, 100), at(260, 100)), (BLUE, [0; 3], BLUE));
        assert_eq!(drawn(LineLook { join: LineJoin::Miter, ..LineLook::default() })(91, 91), BLUE);
        let gradient =
            Gradient { kind: GradientKind::Linear, to: Rgba::rgb(255, 0, 0), angle: 0.0, ..Default::default() };
        let at = drawn(LineLook { gradient: Some(gradient), ..LineLook::default() });
        let (left, right) = (at(102, 300), at(698, 300));
        assert!(left[2] > 245 && left[0] < 10 && right[0] > 245 && right[2] < 10, "{left:?} {right:?}");
    }

    /// How many lines and curves a slide of these shapes comes to.
    fn pieces(objects: Vec<Object>) -> u32 {
        let scene = build_scene(&mut Fonts::new(), Some(&Slide::new(objects)), &Theme::builtin(), 1920, 1080).scene;
        scene.encoding().n_path_segments
    }

    #[test]
    fn dashes_and_line_ends_have_one_limit_over_all_paths_and_shapes_of_a_slide() {
        use sp_model::{LineEnd, LineEndForm, LineLook, Outline};
        let shape = |paths: usize, down: f32, shadow: bool, look: LineLook| {
            let steps = vec![OutlineStep::Move([0.0, 0.0]), OutlineStep::Line([0.0, down])];
            let path = OutlinePath { steps, fill: PathFill::None, line: true };
            let mut object = Object::shape(Shape::Rectangle);
            object.frame = Some(SlideRect { x: 0.0, y: 0.0, w: 1000.0, h: 1000.0 });
            object.fill = None;
            object.stroke = Some(sp_model::StrokeLook { width: 1.0, color: Rgba::WHITE });
            object.shadow = shadow.then(sp_model::Shadow::default);
            object.outline = Outline::new(vec![path; paths]).map(|outline| outline.with_look(look));
            object
        };
        let dashes = || LineLook { dashes: vec![1.0, 1.0], ..LineLook::default() };
        let most = MOST_WITH_DASHES as u32;
        assert!(pieces(vec![shape(1, 1.0, false, dashes())]) >= 500, "one line of a thousand is dashed");
        // Each path of these alone comes to 9,900 dashes and gaps, so one may be dashed.
        for shadow in [false, true] {
            let many = pieces(vec![shape(256, 9.9, shadow, dashes())]);
            assert!(many < most, "256 long paths, shadow {shadow}: {many}");
            let slide = pieces((0..500).map(|_| shape(1, 9.9, shadow, dashes())).collect());
            // (Unbroken lines are never left out, nor the passes of their shadows.)
            assert!(slide < most + 500 * 60, "500 shapes, shadow {shadow}: {slide}");
        }
        let arrow = LineEnd { form: LineEndForm::Triangle, width: 3.0, length: 3.0 };
        let ends = |paths| {
            let look = LineLook { end: Some(arrow), start: Some(arrow), ..LineLook::default() };
            pieces(vec![shape(paths, 1.0, false, look)]) - pieces(vec![shape(paths, 1.0, false, LineLook::default())])
        };
        assert!(ends(1) > 0);
        assert_eq!(ends(256), ends(50), "a hundred ends, of 50 lines with two each");
    }

    /// An outline with no height or width (a straight line across) and one at its limits still
    /// draw, with a line and a shadow.
    #[test]
    fn outlines_at_their_limits_build() {
        let look = |object: &mut Object| {
            object.stroke = Some(sp_model::StrokeLook { width: 10.0, color: Rgba::WHITE });
            object.shadow = Some(sp_model::Shadow::default());
        };
        let across = || {
            let steps = vec![OutlineStep::Move([0.0, 0.0]), OutlineStep::Line([1.0, 1.0])];
            vec![OutlinePath { steps, fill: PathFill::None, line: true }]
        };
        let at = painted_outline(across(), |object| {
            look(object);
            object.frame = Some(SlideRect { x: 100.0, y: 300.0, w: 600.0, h: 0.0 });
        });
        assert_eq!(at(400, 300), [255, 255, 255]);
        drop(painted_outline(across(), |object| {
            look(object);
            object.frame = Some(SlideRect { x: 100.0, y: 300.0, w: 0.0, h: 0.0 });
        }));
        let far = sp_model::Outline::MOST_REACH;
        let mut steps = vec![OutlineStep::Move([-far, -far])];
        for n in 1..sp_model::Outline::MOST_STEPS {
            let to = [if n % 2 == 0 { far } else { 0.5 }, n as f32 / 5000.0];
            steps.push(OutlineStep::Line(to));
        }
        drop(painted_outline(vec![OutlinePath { steps, fill: PathFill::Own, line: true }], |object| {
            look(object);
            let dashes = sp_model::LineLook { dashes: vec![0.5, 0.5], ..Default::default() };
            object.outline = object.outline.take().map(|outline| outline.with_look(dashes));
        }));
    }

    #[test]
    fn every_transition_builds_at_every_stage() {
        let theme = Theme::builtin();
        let mut fonts = Fonts::new();
        let from = build_scene(&mut fonts, Some(&slide("Old", None)), &theme, 640, 360).scene;
        let to = build_scene(&mut fonts, Some(&slide("New", None)), &theme, 640, 360).scene;
        for kind in sp_model::TransitionKind::ALL {
            for direction in sp_model::Direction::ALL {
                for amount in [0.0, 0.3, 0.5, 0.7, 1.0] {
                    let _ = transition(kind, direction, &from, &to, amount, 640, 360);
                }
            }
        }
    }

    #[test]
    fn turned_and_faded_objects_build() {
        let mut s = slide("Turned", Some("Faded"));
        s.objects[0].rotation = 30.0;
        s.objects[1].opacity = 0.4;
        assert!(!build_scene(&mut Fonts::new(), Some(&s), &Theme::builtin(), 640, 360).overflow);
    }

    #[test]
    fn parsed_song_slides_build() {
        let p = parse_song_text("T", "[V]\nA\n--\nБ\n\nC\n");
        let mut fonts = Fonts::new();
        for (_, s) in p.slides() {
            assert!(!build_scene(&mut fonts, Some(s), &Theme::builtin(), 480, 270).overflow);
        }
    }

    #[test]
    fn a_screen_picture_shows_the_scene_it_is_given_and_nothing_else() {
        let mut fonts = Fonts::new();
        let screen = sp_model::Uuid::new_v4();
        let with = |object: Object| Slide::new(vec![object]);
        let paths = |built: &Built| built.scene.encoding().n_paths;
        // What the screen shows: here, three squares.
        let mut source = Scene::new();
        for at in [0.0, 100.0, 200.0] {
            source.fill(Fill::NonZero, Affine::IDENTITY, Color::WHITE, None, &Rect::new(at, 0.0, at + 50.0, 50.0));
        }
        let picture = || vec![ScreenPicture { screen, scene: source.clone(), width: 1920, height: 1080 }];
        let theme = Theme::builtin();
        let empty = paths(&build_scene(&mut fonts, Some(&with(Object::shape(Shape::Rectangle))), &theme, 960, 540));
        let alone = build_scene(&mut fonts, Some(&with(Object::screen(Some(screen)))), &theme, 960, 540);
        let shown = with_screen_pictures(picture(), || {
            build_scene(&mut fonts, Some(&with(Object::screen(Some(screen)))), &theme, 960, 540)
        });
        // Without its picture it draws nothing (no stand-in on the screens' thread); with it,
        // the three squares, clipped to its place.
        assert!(paths(&alone) < empty, "a rectangle draws its fill; a bare screen picture nothing");
        assert!(paths(&shown) >= paths(&alone) + 3, "{} and {}", paths(&shown), paths(&alone));
        // A picture of another screen, or one given only while another scene was built, is not shown.
        let other = with_screen_pictures(picture(), || {
            build_scene(&mut fonts, Some(&with(Object::screen(Some(sp_model::Uuid::new_v4())))), &theme, 960, 540)
        });
        assert_eq!(paths(&other), paths(&alone));
        let after = build_scene(&mut fonts, Some(&with(Object::screen(Some(screen)))), &theme, 960, 540);
        assert_eq!(paths(&after), paths(&alone));
        // In the operator's window it has a stand-in, so it can be seen and moved.
        show_placeholders(true);
        let stand_in = build_scene(&mut fonts, Some(&with(Object::screen(Some(screen)))), &theme, 960, 540);
        show_placeholders(false);
        assert!(paths(&stand_in) > paths(&alone));
    }
}
