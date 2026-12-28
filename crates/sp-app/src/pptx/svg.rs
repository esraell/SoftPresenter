//! Icons kept as SVG only: drawn as a picture when a slide shows one. (Most have a PNG beside them, which
//! is taken then.) No library here reads SVG, and icons need little of it: paths and plain forms, groups,
//! places, and one colour each for fill and line, said by the element, by its `style`, or by its class.
//!
//! **Whole or not at all.** Anything else that shows (a gradient, words, a mask, a filter, another
//! picture, a script) refuses the icon, and its slide keeps its mark. Nothing is ever fetched: a link is
//! refused like the rest. Sizes, depth, forms and numbers have an end, as the file is anybody's.

use sp_render::vello::Scene;
use sp_render::vello::kurbo::{
    Affine, BezPath, Cap, Circle, Ellipse, Join, Point, Rect, RoundedRect, Shape as _, Stroke, Vec2,
};
use sp_render::vello::peniko::{Color, Fill};

use super::*;

const NAMESPACE: &str = "http://www.w3.org/2000/svg";
const LARGEST: usize = 1024 * 1024;
const MOST_ELEMENTS: usize = 5_000;
const MOST_FORMS: usize = 1_000;
/// The lines and curves of all its forms. (Those of the icons presentation programs offer have some 50.
/// 250,000 took 8 s to draw, and 2.3 GB.)
const MOST_STEPS: usize = 5_000;
const MOST_RULES: usize = 1_000;
/// The most bytes of drawn icons kept to be used again while a deck is read; past it they are drawn anew.
const MOST_KEPT: usize = 64 * 1024 * 1024;
/// The longer side of the picture made of one, in dots: as wide as a slide on most screens.
const LONGER: f64 = 1920.0;
/// How far from the picture anything may lie, in its dots.
const FARTHEST: f64 = 1e5;

/// Why one isn't drawn: words of ours, never the file's.
type No = &'static str;

/// The bytes of a picture of the deck, as one the app reads.
pub(super) enum Media<'p> {
    /// As it is in the file.
    There(&'p [u8]),
    /// A PNG, drawn from an SVG.
    Drawn(Rc<Vec<u8>>),
}

impl std::ops::Deref for Media<'_> {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Media::There(bytes) => bytes,
            Media::Drawn(bytes) => bytes,
        }
    }
}

/// The icons drawn, by the part of each; `None` for one that isn't.
#[derive(Default)]
pub(super) struct Icons {
    made: HashMap<String, Option<Rc<Vec<u8>>>>,
    size: usize,
}

impl Icons {
    pub(super) fn keep(&mut self, path: &str, icon: Option<Rc<Vec<u8>>>) {
        let more = icon.as_ref().map_or(0, |icon| icon.len());
        if self.size + more > MOST_KEPT {
            self.made.retain(|_, icon| icon.is_none());
            self.size = 0;
        }
        self.size += more;
        self.made.insert(path.to_owned(), icon);
    }

    pub(super) fn of(&self, path: &str) -> Option<Option<Rc<Vec<u8>>>> {
        self.made.get(path).cloned()
    }
}

/// The link of a blip to its picture: to its drawing where it has no other.
pub(super) fn picture_id<'a>(blip: Node<'a, '_>) -> Option<&'a str> {
    let drawing = || blip.descendants().filter(|n| is(*n, "svgBlip")).find_map(|n| r_attr(n, "embed"));
    r_attr(blip, "embed").filter(|id| !id.is_empty()).or_else(drawing)
}

impl<'p> Reader<'p> {
    /// The picture of this part, and the ending of its kind of file.
    pub(super) fn media(&self, path: &str) -> Option<(Media<'p>, String)> {
        let bytes = self.package.media.get(path)?;
        let ending = path.rsplit('.').next().unwrap_or("png").to_ascii_lowercase();
        if ending != "svg" {
            return Some((Media::There(bytes), ending));
        }
        let found = self.icons.borrow().of(path);
        let made = found.unwrap_or_else(|| {
            let made = self.icon(bytes).map(Rc::new);
            self.icons.borrow_mut().keep(path, made.clone());
            made
        });
        made.map(|png| (Media::Drawn(png), "png".to_owned()))
    }

    fn icon(&self, bytes: &[u8]) -> Option<Vec<u8>> {
        if bytes.len() > LARGEST || !self.counts.add(|now| &mut now.cut, 1) {
            return None;
        }
        let text = letters_of(bytes);
        let document = parse(&text)?;
        if !self.counts.add(|now| &mut now.nodes, held(&document)) {
            return None;
        }
        let drawn = drawing(&document).and_then(|(icon, [wide, high])| {
            // (Each form may be as large as the picture, and each step go right across it.)
            let dots = (wide as usize * high as usize).div_ceil(1_000) * (1 + icon.forms / 10 + icon.steps / 500);
            if !self.counts.add(|now| &mut now.unpacked, dots) {
                return Err("too much");
            }
            let mut painter = sp_render::ProcessorPainter::new();
            let dots = painter.paint(&icon.scene, wide, high, true, &[]).map_err(|_| "not painted")?;
            let mut png = std::io::Cursor::new(Vec::new());
            let colours = image::ExtendedColorType::Rgba8;
            image::write_buffer_with_format(&mut png, dots, wide, high, colours, image::ImageFormat::Png)
                .map_err(|_| "not written")?;
            let png = png.into_inner();
            if self.counts.add(|now| &mut now.cut_size, png.len()) { Ok(png) } else { Err("too much") }
        });
        drawn.inspect_err(|why| crate::applog::event("slides", &format!("An icon isn't drawn: {why}"))).ok()
    }
}

#[derive(Clone, Copy)]
enum Paint {
    None,
    /// What `color` is where it is used (`currentColor`).
    Own,
    Of([u8; 3]),
}

/// What goes on from a group to what is in it.
#[derive(Clone)]
struct Look {
    fill: Paint,
    fill_opacity: f32,
    rule: Fill,
    line: Paint,
    line_opacity: f32,
    width: f64,
    cap: Cap,
    join: Join,
    miter: f64,
    /// Its `color`.
    colour: [u8; 3],
    hidden: bool,
}

impl Look {
    fn colour_of(&self, paint: Paint) -> Option<[u8; 3]> {
        match paint {
            Paint::None => None,
            Paint::Own => Some(self.colour),
            Paint::Of(colour) => Some(colour),
        }
    }
}

/// What an element has for itself.
struct Own {
    opacity: f32,
    left_out: bool,
}

/// The classes of a `style` element, and what each sets.
type Rules<'t> = Vec<(&'t str, Vec<(&'t str, &'t str)>)>;

struct Icon<'t> {
    rules: Rules<'t>,
    scene: Scene,
    elements: usize,
    forms: usize,
    steps: usize,
}

/// An icon drawn, and how large in dots. (Its rules are used up: they are of its text.)
fn drawing(document: &Document) -> Result<(Icon<'static>, [u32; 2]), No> {
    let root = document.root_element();
    if !named(root, "svg") {
        return Err("no drawing");
    }
    if root.attribute("transform").is_some() {
        return Err("its frame");
    }
    // (Rules for paper only, or for another screen.)
    if document.descendants().any(|n| named(n, "style") && n.attribute("media").is_some_and(|of| of != "all")) {
        return Err("its style");
    }
    let sheets: Vec<String> = document
        .descendants()
        .filter(|n| named(*n, "style"))
        .map(|n| n.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect::<String>())
        .map(|sheet| without_remarks(&sheet))
        .collect::<Result<_, No>>()?;
    let mut rules = Vec::new();
    sheets.iter().try_for_each(|sheet| read_rules(sheet, &mut rules))?;
    let (place, size) = frame_of(root)?;
    let mut icon = Icon { rules, scene: Scene::new(), elements: 0, forms: 0, steps: 0 };
    let plain = Look {
        fill: Paint::Of([0; 3]),
        fill_opacity: 1.0,
        rule: Fill::NonZero,
        line: Paint::None,
        line_opacity: 1.0,
        width: 1.0,
        cap: Cap::Butt,
        join: Join::Miter,
        miter: 4.0,
        colour: [0; 3],
        hidden: false,
    };
    icon.group(root, &plain, place)?;
    if icon.forms == 0 { Err("nothing in it") } else { Ok((Icon { rules: Vec::new(), ..icon }, size)) }
}

fn named(node: Node, name: &str) -> bool {
    node.is_element() && node.tag_name().name() == name && node.tag_name().namespace() == Some(NAMESPACE)
}

/// Where the numbers of a drawing are in its picture, and how large that is.
fn frame_of(root: Node) -> Result<(Affine, [u32; 2]), No> {
    let side = |name: &str| root.attribute(name).and_then(|side| length(side).ok()).filter(|side| *side > 0.0);
    let own = side("width").zip(side("height"));
    let inside = match root.attribute("viewBox") {
        Some(all) => {
            let [x, y, wide, high] = numbers(all)?[..] else { return Err("its frame") };
            Rect::new(x, y, x + wide, y + high)
        }
        None => own.map(|(wide, high)| Rect::new(0.0, 0.0, wide, high)).ok_or("its frame")?,
    };
    if inside.width() <= 0.0 || inside.height() <= 0.0 {
        return Err("its frame");
    }
    let (wide, high) = own.unwrap_or((inside.width(), inside.height()));
    let shape = wide / high;
    if !(0.01..=100.0).contains(&shape) {
        return Err("its frame");
    }
    let (wide, high) = if shape >= 1.0 { (LONGER, LONGER / shape) } else { (LONGER * shape, LONGER) };
    let by = Vec2::new(wide / inside.width(), high / inside.height());
    // Whole and in the middle, where its shape isn't the frame's.
    let by = match root.attribute("preserveAspectRatio").map(str::trim) {
        None | Some("xMidYMid" | "xMidYMid meet") => Vec2::new(by.x.min(by.y), by.x.min(by.y)),
        Some("none") => by,
        Some(_) => return Err("its frame"),
    };
    let place = Affine::translate((wide / 2.0, high / 2.0))
        * Affine::scale_non_uniform(by.x, by.y)
        * Affine::translate(-inside.center().to_vec2());
    Ok((place, [wide, high].map(|side| (side.round() as u32).max(1))))
}

impl<'t> Icon<'t> {
    /// What is in a group, drawn one after the other. (How deep they go was looked at before.)
    fn group(&mut self, group: Node, look: &Look, place: Affine) -> Result<(), No> {
        let (look, own) = self.look_of(group, look)?;
        if own.left_out {
            return Ok(());
        }
        if own.opacity < 1.0 {
            return Err("a group that lets through");
        }
        // (The outermost has no place of its own.)
        let own = if group.parent_element().is_some() { group.attribute("transform") } else { None };
        let place = place * own.map_or(Ok(Affine::IDENTITY), moved)?;
        for node in group.children().filter(Node::is_element) {
            self.elements += 1;
            if self.elements > MOST_ELEMENTS {
                return Err("too much");
            }
            // (Another program's own notes.)
            if node.tag_name().namespace() != Some(NAMESPACE) {
                continue;
            }
            match node.tag_name().name() {
                "g" => self.group(node, &look, place)?,
                // What shows only where something names it, which is refused there.
                "defs" | "title" | "desc" | "metadata" | "style" | "symbol" | "clipPath" | "mask" | "filter"
                | "marker" | "pattern" | "linearGradient" | "radialGradient" => {}
                _ => self.form(node, &look, place)?,
            }
        }
        Ok(())
    }

    fn form(&mut self, node: Node, look: &Look, place: Affine) -> Result<(), No> {
        let path = path_of(node)?;
        self.steps += path.elements().len();
        if self.steps > MOST_STEPS {
            return Err("too much");
        }
        let (look, own) = self.look_of(node, look)?;
        if own.left_out || look.hidden || path.elements().is_empty() {
            return Ok(());
        }
        let place = place * node.attribute("transform").map_or(Ok(Affine::IDENTITY), moved)?;
        let line = look.colour_of(look.line).filter(|_| look.width > 0.0 && look.line_opacity > 0.0);
        let fill = look.colour_of(look.fill).filter(|_| look.fill_opacity > 0.0);
        if own.opacity < 1.0 && line.is_some() && fill.is_some() {
            return Err("a form that lets through");
        }
        let scale = place.determinant().abs().sqrt();
        let around = place.transform_rect_bbox(path.control_box());
        let near = |side: f64| side.is_finite() && side.abs() <= FARTHEST;
        if ![around.x0, around.y0, around.x1, around.y1, look.width * scale].into_iter().all(near) {
            return Err("too far away");
        }
        // (So that an icon of nothing that shows is one that isn't drawn.)
        if fill.is_none() && line.is_none() {
            return Ok(());
        }
        self.forms += 1;
        if self.forms > MOST_FORMS {
            return Err("too much");
        }
        let ink = |[red, green, blue]: [u8; 3], opacity: f32| {
            Color::from_rgb8(red, green, blue).multiply_alpha((opacity * own.opacity).clamp(0.0, 1.0))
        };
        if let Some(fill) = fill {
            self.scene.fill(look.rule, place, ink(fill, look.fill_opacity), None, &path);
        }
        if let Some(line) = line {
            let stroke = Stroke::new(look.width).with_caps(look.cap).with_join(look.join).with_miter_limit(look.miter);
            self.scene.stroke(&stroke, place, ink(line, look.line_opacity), None, &path);
        }
        Ok(())
    }

    /// How an element is drawn: what it says itself, over that what its classes say, over that its
    /// `style`; else as the group it is in.
    fn look_of(&self, node: Node, above: &Look) -> Result<(Look, Own), No> {
        let (mut look, mut own) = (above.clone(), Own { opacity: 1.0, left_out: false });
        for said in node.attributes().filter(|said| said.namespace().is_none()) {
            set(&mut look, &mut own, said.name(), said.value())?;
        }
        if let Some(classes) = node.attribute("class") {
            let has = |name: &str| classes.split_ascii_whitespace().any(|class| class == name);
            for (_, sets) in self.rules.iter().filter(|(class, _)| has(class)) {
                sets.iter().try_for_each(|(name, value)| set_by_style(&mut look, &mut own, name, value))?;
            }
        }
        if let Some(style) = node.attribute("style") {
            for (name, value) in declarations(&without_remarks(style)?)? {
                set_by_style(&mut look, &mut own, name, value)?;
            }
        }
        Ok((look, own))
    }
}

fn set_by_style(look: &mut Look, own: &mut Own, name: &str, value: &str) -> Result<(), No> {
    // (Written so, these are places too, with units of their own.)
    if matches!(name, "transform" | "d" | "x" | "y" | "width" | "height" | "cx" | "cy" | "r" | "rx" | "ry") {
        return Err("a place in its style");
    }
    set(look, own, name, value)
}

fn set(look: &mut Look, own: &mut Own, name: &str, value: &str) -> Result<(), No> {
    let value = value.trim();
    let share = |value: &str| {
        let share = value.parse::<f32>().ok().filter(|share| share.is_finite());
        share.map(|share| share.clamp(0.0, 1.0)).ok_or("how much shows through")
    };
    if value == "inherit" && matches!(name, "opacity" | "display") {
        return Err("a look from its group");
    }
    match name {
        _ if value == "inherit" => {}
        "color" => match paint(value)? {
            Paint::Of(colour) => look.colour = colour,
            // (The one of the group it is in.)
            Paint::Own => {}
            Paint::None => return Err("a colour"),
        },
        "fill" => look.fill = paint(value)?,
        "stroke" => look.line = paint(value)?,
        "fill-opacity" => look.fill_opacity = share(value)?,
        "stroke-opacity" => look.line_opacity = share(value)?,
        "opacity" => own.opacity = share(value)?,
        "fill-rule" => {
            look.rule = match value {
                "nonzero" => Fill::NonZero,
                "evenodd" => Fill::EvenOdd,
                _ => return Err("how it is filled"),
            }
        }
        "stroke-width" => look.width = length(value)?.max(0.0),
        "stroke-miterlimit" => look.miter = length(value)?.max(1.0),
        "stroke-linecap" => {
            look.cap = match value {
                "butt" => Cap::Butt,
                "round" => Cap::Round,
                "square" => Cap::Square,
                _ => return Err("a line's ends"),
            }
        }
        "stroke-linejoin" => {
            look.join = match value {
                "miter" => Join::Miter,
                "round" => Join::Round,
                "bevel" => Join::Bevel,
                _ => return Err("a line's corners"),
            }
        }
        "display" => own.left_out = value == "none",
        "visibility" => look.hidden = value != "visible",
        "clip-path" | "mask" | "filter" | "marker" | "marker-start" | "marker-mid" | "marker-end"
        | "stroke-dasharray" | "transform-origin" | "transform-box" | "paint-order" | "vector-effect"
        | "mix-blend-mode"
            if !matches!(value, "none" | "normal") =>
        {
            return Err("a cut, a dash or a mixing");
        }
        _ => {}
    }
    Ok(())
}

fn paint(value: &str) -> Result<Paint, No> {
    if let Some(digits) = value.strip_prefix('#') {
        let digit = |at: usize| digits.as_bytes().get(at).and_then(|d| char::from(*d).to_digit(16)).ok_or("a colour");
        let two = |at: usize| Ok::<_, No>((digit(at)? * 16 + digit(at + 1)?) as u8);
        return match digits.len() {
            3 => Ok(Paint::Of([digit(0)?, digit(1)?, digit(2)?].map(|d| (d * 17) as u8))),
            6 => Ok(Paint::Of([two(0)?, two(2)?, two(4)?])),
            _ => Err("a colour"),
        };
    }
    let lower = value.to_ascii_lowercase();
    if let Some(all) = lower.strip_prefix("rgb(").and_then(|all| all.strip_suffix(')')) {
        let [red, green, blue] = numbers(all)?[..] else { return Err("a colour") };
        return Ok(Paint::Of([red, green, blue].map(|part| part.round().clamp(0.0, 255.0) as u8)));
    }
    Ok(Paint::Of(match &lower[..] {
        "none" | "transparent" => return Ok(Paint::None),
        "currentcolor" => return Ok(Paint::Own),
        "black" => [0; 3],
        "white" => [255; 3],
        "gray" | "grey" => [128; 3],
        "silver" => [192; 3],
        "red" => [255, 0, 0],
        "lime" => [0, 255, 0],
        "green" => [0, 128, 0],
        "blue" => [0, 0, 255],
        "navy" => [0, 0, 128],
        "yellow" => [255, 255, 0],
        "orange" => [255, 165, 0],
        "purple" => [128, 0, 128],
        // (Others by name, and gradients, which are links.)
        _ => return Err("a colour"),
    }))
}

/// One number, in the drawing's own measure.
fn length(value: &str) -> Result<f64, No> {
    let value = value.trim();
    let number = value.strip_suffix("px").unwrap_or(value).parse::<f64>().ok();
    number.filter(|number| number.is_finite() && number.abs() <= 1e6).ok_or("a size")
}

fn numbers(all: &str) -> Result<Vec<f64>, No> {
    all.split(|c: char| c == ',' || c.is_ascii_whitespace()).filter(|one| !one.is_empty()).map(length).collect()
}

/// A `transform`: places set one after the other.
fn moved(all: &str) -> Result<Affine, No> {
    let (mut place, mut rest) = (Affine::IDENTITY, all.trim());
    while !rest.is_empty() {
        let (name, after) = rest.split_once('(').ok_or("its place")?;
        let (inside, after) = after.split_once(')').ok_or("its place")?;
        let turn = |degrees: f64| degrees.to_radians();
        place *= match (name.trim(), &numbers(inside)?[..]) {
            ("matrix", &[a, b, c, d, e, f]) => Affine::new([a, b, c, d, e, f]),
            ("translate", &[x]) => Affine::translate((x, 0.0)),
            ("translate", &[x, y]) => Affine::translate((x, y)),
            ("scale", &[both]) => Affine::scale(both),
            ("scale", &[x, y]) => Affine::scale_non_uniform(x, y),
            ("rotate", &[by]) => Affine::rotate(turn(by)),
            ("rotate", &[by, x, y]) => Affine::rotate_about(turn(by), Point::new(x, y)),
            ("skewX", &[by]) => Affine::skew(turn(by).tan(), 0.0),
            ("skewY", &[by]) => Affine::skew(0.0, turn(by).tan()),
            _ => return Err("its place"),
        };
        rest = after.trim_start_matches(|c: char| c == ',' || c.is_ascii_whitespace());
    }
    Ok(place)
}

/// The path of a form; an element that isn't one is refused.
fn path_of(node: Node) -> Result<BezPath, No> {
    let side = |name: &str| node.attribute(name).map_or(Ok(0.0), length);
    let round = 0.001;
    Ok(match node.tag_name().name() {
        "path" => {
            let steps = node.attribute("d").unwrap_or_default();
            if !steps_in_reason(steps) {
                return Err("its numbers");
            }
            BezPath::from_svg(steps).map_err(|_| "a path")?
        }
        "rect" => {
            let (x, y, wide, high) = (side("x")?, side("y")?, side("width")?, side("height")?);
            if wide <= 0.0 || high <= 0.0 {
                return Ok(BezPath::new());
            }
            let all = Rect::new(x, y, x + wide, y + high);
            let corner = |name: &str| node.attribute(name).filter(|side| side.trim() != "auto").map(length).transpose();
            let (across, down) = (corner("rx")?, corner("ry")?);
            let (across, down) = (across.or(down).unwrap_or(0.0), down.or(across).unwrap_or(0.0));
            let (across, down) = (across.clamp(0.0, wide / 2.0), down.clamp(0.0, high / 2.0));
            if across == 0.0 || down == 0.0 {
                all.to_path(round)
            } else {
                // (Ours are as high as wide: made so, and stretched.)
                let by = down / across;
                let even = Rect::new(all.x0, all.y0 / by, all.x1, all.y1 / by);
                Affine::scale_non_uniform(1.0, by) * RoundedRect::from_rect(even, across).to_path(round)
            }
        }
        "circle" if side("r")? > 0.0 => Circle::new((side("cx")?, side("cy")?), side("r")?).to_path(round),
        "ellipse" if side("rx")? > 0.0 && side("ry")? > 0.0 => {
            Ellipse::new((side("cx")?, side("cy")?), (side("rx")?, side("ry")?), 0.0).to_path(round)
        }
        "circle" | "ellipse" => BezPath::new(),
        "line" => through(&[side("x1")?, side("y1")?, side("x2")?, side("y2")?], false)?,
        "polyline" => through(&numbers(node.attribute("points").unwrap_or_default())?, false)?,
        "polygon" => through(&numbers(node.attribute("points").unwrap_or_default())?, true)?,
        "text" => return Err("words"),
        "image" | "use" | "foreignObject" => return Err("something from elsewhere"),
        "script" | "animate" | "animateTransform" | "animateMotion" | "set" => return Err("something that moves"),
        _ => return Err("something unknown"),
    })
}

fn through(numbers: &[f64], closed: bool) -> Result<BezPath, No> {
    let (points, []) = numbers.as_chunks::<2>() else { return Err("a path") };
    let mut path = BezPath::new();
    for (at, [x, y]) in points.iter().enumerate() {
        if at == 0 { path.move_to((*x, *y)) } else { path.line_to((*x, *y)) }
    }
    if closed && !points.is_empty() {
        path.close_path();
    }
    Ok(path)
}

/// Whether the numbers of a path are such as drawings have: an arc of a vast size is cut into so many
/// pieces that it never ends.
fn steps_in_reason(steps: &str) -> bool {
    let (mut long, mut most) = (0, 7);
    let mut all = steps.bytes().peekable();
    while let Some(c) = all.next() {
        match c {
            b'0'..=b'9' => long += 1,
            b'.' => (long, most) = (0, 20),
            // (Some write 1e-7 for next to nothing; what is larger than all icons has no minus.)
            b'e' | b'E' if all.peek() == Some(&b'-') => (long, most) = (0, 2),
            b'e' | b'E' => return false,
            // (The minus of such a one.)
            b'-' if most == 2 && long == 0 => {}
            _ => (long, most) = (0, 7),
        }
        if long > most {
            return false;
        }
    }
    true
}

fn without_remarks(sheet: &str) -> Result<String, No> {
    let (mut made, mut rest) = (String::new(), sheet);
    while let Some((before, after)) = rest.split_once("/*") {
        made.push_str(before);
        rest = after.split_once("*/").ok_or("its style")?.1;
    }
    Ok(made + rest)
}

fn declarations(all: &str) -> Result<Vec<(&str, &str)>, No> {
    let each = all.split(';').map(str::trim).filter(|one| !one.is_empty());
    each.map(|one| {
        let (name, value) = one.split_once(':').ok_or("its style")?;
        // (One that is said to be stronger than others.)
        if value.contains('!') { Err("its style") } else { Ok((name.trim(), value.trim())) }
    })
    .collect()
}

/// Reads rules for classes, `.a, .b { fill: red }`; any other kind may matter, and is refused.
fn read_rules<'t>(sheet: &'t str, rules: &mut Rules<'t>) -> Result<(), No> {
    let mut rest = sheet.trim();
    while !rest.is_empty() {
        let (names, after) = rest.split_once('{').ok_or("its style")?;
        let (inside, after) = after.split_once('}').ok_or("its style")?;
        let sets = declarations(inside)?;
        for name in names.split(',') {
            let name = name.trim().strip_prefix('.').ok_or("its style")?;
            let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
            if name.is_empty() || !name.chars().all(plain) || rules.len() >= MOST_RULES {
                return Err("its style");
            }
            rules.push((name, sets.clone()));
        }
        rest = after.trim();
    }
    Ok(())
}
