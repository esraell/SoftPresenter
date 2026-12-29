//! What the Edit view does to a slide, kept apart from how it is drawn: finding the object
//! under the pointer, moving and resizing it, adding and deleting objects, and undo.

use sp_engine::{Show, SlideRef};
use sp_model::paragraphs::WholeBox;
use sp_model::{Object, ObjectKind, SLIDE_HEIGHT, SLIDE_WIDTH, Slide, SlideRect, TextStyle, Theme, Uuid};
use sp_render::object_frame;

use crate::i18n::{t, tf, tg, tgf, tk};

/// An object cannot be made smaller than this on either side, in slide units.
pub const MIN_SIDE: f32 = 20.0;
/// The furthest an object is placed from the slide's corner, and the most it measures, in slide
/// units: far past any slide, and a number every saved file and the renderer can take.
pub const FARTHEST: f32 = 100_000.0;
/// How many changes can be undone.
const UNDO_LIMIT: usize = 200;
/// How far a duplicate or a repeated paste moves in each direction, in slide units.
pub const PASTE_OFFSET: f32 = 40.0;

/// One of the eight places an object can be resized from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

impl Handle {
    pub const ALL: [Handle; 8] = [
        Handle::TopLeft,
        Handle::Top,
        Handle::TopRight,
        Handle::Right,
        Handle::BottomRight,
        Handle::Bottom,
        Handle::BottomLeft,
        Handle::Left,
    ];

    /// The handles a frame has. A line lies in a box of no height: it has one at each end, which make
    /// it longer or shorter, and its middle is there to move it by.
    pub fn of(frame: SlideRect) -> impl Iterator<Item = Handle> {
        let (flat, thin) = (frame.h <= 0.0, frame.w <= 0.0);
        Handle::ALL.into_iter().filter(move |handle| {
            !(flat && (handle.moves_top() || handle.moves_bottom()))
                && !(thin && (handle.moves_left() || handle.moves_right()))
        })
    }

    /// Where the handle sits on a frame, in slide units.
    pub fn position(self, frame: SlideRect) -> (f32, f32) {
        let (left, right, mid_x) = (frame.x, frame.x + frame.w, frame.x + frame.w / 2.0);
        let (top, bottom, mid_y) = (frame.y, frame.y + frame.h, frame.y + frame.h / 2.0);
        match self {
            Handle::TopLeft => (left, top),
            Handle::Top => (mid_x, top),
            Handle::TopRight => (right, top),
            Handle::Right => (right, mid_y),
            Handle::BottomRight => (right, bottom),
            Handle::Bottom => (mid_x, bottom),
            Handle::BottomLeft => (left, bottom),
            Handle::Left => (left, mid_y),
        }
    }

    fn moves_left(self) -> bool {
        matches!(self, Handle::TopLeft | Handle::Left | Handle::BottomLeft)
    }

    fn moves_right(self) -> bool {
        matches!(self, Handle::TopRight | Handle::Right | Handle::BottomRight)
    }

    fn moves_top(self) -> bool {
        matches!(self, Handle::TopLeft | Handle::Top | Handle::TopRight)
    }

    fn moves_bottom(self) -> bool {
        matches!(self, Handle::BottomLeft | Handle::Bottom | Handle::BottomRight)
    }
}

/// The handle of a frame within `reach` of a point, if any.
/// The handle a press is on: the nearest within reach, so on a small box, where handles
/// crowd together, the one meant is the one taken.
pub fn handle_at(frame: SlideRect, point: (f32, f32), reach: f32) -> Option<Handle> {
    let distance = |handle: &Handle| {
        let (x, y) = handle.position(frame);
        (point.0 - x).abs().max((point.1 - y).abs())
    };
    Handle::of(frame).filter(|handle| distance(handle) <= reach).min_by(|a, b| distance(a).total_cmp(&distance(b)))
}

/// A frame moved by a distance.
pub fn moved(frame: SlideRect, by: (f32, f32)) -> SlideRect {
    SlideRect { x: frame.x + by.0, y: frame.y + by.1, ..frame }
}

/// A frame resized by dragging one handle a distance. The opposite side stays where it is,
/// and the frame never gets smaller than [`MIN_SIDE`].
/// A resized frame brought back to the proportions it started with, keeping the corner
/// opposite the handle where it is. Only corner handles do this; sides resize freely.
pub fn same_shape(from: SlideRect, handle: Handle, free: SlideRect) -> SlideRect {
    let corner = (handle.moves_left() || handle.moves_right()) && (handle.moves_top() || handle.moves_bottom());
    if !corner || from.w <= 0.0 || from.h <= 0.0 {
        return free;
    }
    // Follow whichever side was dragged further, in proportion.
    let scale = (free.w / from.w).max(free.h / from.h);
    let (w, h) = ((from.w * scale).max(MIN_SIDE), (from.h * scale).max(MIN_SIDE));
    let x = if handle.moves_left() { free.x + free.w - w } else { free.x };
    let y = if handle.moves_top() { free.y + free.h - h } else { free.y };
    SlideRect { x, y, w, h }
}

pub fn resized(frame: SlideRect, handle: Handle, by: (f32, f32)) -> SlideRect {
    let (mut left, mut top) = (frame.x, frame.y);
    let (mut right, mut bottom) = (frame.x + frame.w, frame.y + frame.h);
    if handle.moves_left() {
        left = (left + by.0).min(right - MIN_SIDE);
    }
    if handle.moves_right() {
        right = (right + by.0).max(left + MIN_SIDE);
    }
    if handle.moves_top() {
        top = (top + by.1).min(bottom - MIN_SIDE);
    }
    if handle.moves_bottom() {
        bottom = (bottom + by.1).max(top + MIN_SIDE);
    }
    SlideRect { x: left, y: top, w: right - left, h: bottom - top }
}

/// True when a point is inside a frame that has been turned about its centre.
fn contains(frame: SlideRect, rotation: f32, point: (f32, f32)) -> bool {
    let (cx, cy) = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
    // Turn the point back by the object's rotation and test against the upright frame.
    let (sin, cos) = (-rotation).to_radians().sin_cos();
    let (dx, dy) = (point.0 - cx, point.1 - cy);
    let (x, y) = (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos);
    x >= frame.x && x <= frame.x + frame.w && y >= frame.y && y <= frame.y + frame.h
}

/// A text box, which on a theme's layout is one of its boxes for the words, or its fixed text:
/// not linked text, which shows what it is linked to, never a slide's words.
fn is_text(object: &Object) -> bool {
    matches!(object.kind, ObjectKind::Text { .. }) && !object.is_linked_text()
}

/// The topmost object under a point, in slide units. A line, or anything else no thicker than
/// `reach`, is under the point when it is that near: it is hard to hit, and mostly lies over a box
/// or a picture as large as the slide.
pub fn object_at(slide: &Slide, theme: &Theme, point: (f32, f32), reach: f32) -> Option<Uuid> {
    // Clicks pass through objects that are hidden or locked to whatever is behind them.
    slide
        .objects
        .iter()
        .rev()
        .filter(|o| !o.hidden && !o.locked)
        .find(|o| {
            let frame = object_frame(slide, o, theme);
            let line = o.stroke.map_or(0.0, |line| line.width / 2.0);
            let near = if frame.w.min(frame.h) <= reach { reach + line } else { 0.0 };
            contains(grown(frame, near), o.rotation, point)
        })
        .map(|o| o.id)
}

/// A frame larger by this much on every side.
fn grown(frame: SlideRect, by: f32) -> SlideRect {
    SlideRect { x: frame.x - by, y: frame.y - by, w: frame.w + 2.0 * by, h: frame.h + 2.0 * by }
}

/// A line across the slide that a dragged object is lined up with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Guide {
    /// A line down the slide at this x.
    Down(f32),
    /// A line across the slide at this y.
    Across(f32),
}

/// The safe edge: the margin kept clear round the slide, in slide units (a twentieth of its
/// width and height). Text placed inside it is never tight against the edge of a screen.
pub const SAFE_EDGE: (f32, f32) = (SLIDE_WIDTH * 0.05, SLIDE_HEIGHT * 0.05);

/// How near, in slide units, a dragged object must come to a line to be pulled onto it.
const SNAP: f32 = 14.0;

/// How far apart the grid's lines are, in slide units: 16 across and 9 down.
pub const GRID: f32 = 120.0;

/// The lines a box can be lined up with: the slide's edges and middle, the safe edge inside
/// them, and the edges and middles of the other objects. Down-lines (x) and across-lines (y).
fn lines(others: &[SlideRect], grid: bool) -> (Vec<f32>, Vec<f32>) {
    let mut down = vec![0.0, SAFE_EDGE.0, SLIDE_WIDTH / 2.0, SLIDE_WIDTH - SAFE_EDGE.0, SLIDE_WIDTH];
    let mut across = vec![0.0, SAFE_EDGE.1, SLIDE_HEIGHT / 2.0, SLIDE_HEIGHT - SAFE_EDGE.1, SLIDE_HEIGHT];
    // With the grid showing, its lines pull too.
    if grid {
        let steps = |size: f32| (1..(size / GRID) as usize).map(|n| n as f32 * GRID).collect::<Vec<f32>>();
        down.extend(steps(SLIDE_WIDTH));
        across.extend(steps(SLIDE_HEIGHT));
    }
    for other in others {
        down.extend([other.x, other.x + other.w / 2.0, other.x + other.w]);
        across.extend([other.y, other.y + other.h / 2.0, other.y + other.h]);
    }
    (down, across)
}

/// The line nearest a position, if one is near enough to pull onto.
fn near(lines: &[f32], at: f32) -> Option<f32> {
    lines
        .iter()
        .copied()
        .filter(|line| (line - at).abs() <= SNAP)
        .min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()))
}

/// Pulls a frame being moved onto nearby lines. Returns the frame, moved if it was near one,
/// and the lines it now sits on.
#[cfg(test)]
pub fn snapped(frame: SlideRect, others: &[SlideRect]) -> (SlideRect, Vec<Guide>) {
    snapped_on(frame, others, false)
}

/// As `snapped`, with the grid's lines pulling too when `grid` is true.
pub fn snapped_on(frame: SlideRect, others: &[SlideRect], grid: bool) -> (SlideRect, Vec<Guide>) {
    let (down, across) = lines(others, grid);
    // The nearest line to any of the frame's own three (start, middle, end) along one way.
    let nearest = |lines: &[f32], start: f32, size: f32| -> Option<(f32, f32)> {
        [start, start + size / 2.0, start + size]
            .into_iter()
            .filter_map(|own| near(lines, own).map(|line| (line - own, line)))
            .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
    };
    let mut frame = frame;
    let mut guides = Vec::new();
    if let Some((by, line)) = nearest(&down, frame.x, frame.w) {
        frame.x += by;
        guides.push(Guide::Down(line));
    }
    if let Some((by, line)) = nearest(&across, frame.y, frame.h) {
        frame.y += by;
        guides.push(Guide::Across(line));
    }
    (frame, guides)
}

/// Pulls the edges a handle is dragging onto nearby lines, leaving the other edges where they
/// are. Returns the frame and the lines its dragged edges now sit on.
#[cfg(test)]
pub fn snapped_resize(frame: SlideRect, handle: Handle, others: &[SlideRect]) -> (SlideRect, Vec<Guide>) {
    snapped_resize_on(frame, handle, others, false)
}

/// As `snapped_resize`, with the grid's lines pulling too when `grid` is true.
pub fn snapped_resize_on(
    frame: SlideRect,
    handle: Handle,
    others: &[SlideRect],
    grid: bool,
) -> (SlideRect, Vec<Guide>) {
    let (down, across) = lines(others, grid);
    let (mut left, mut top) = (frame.x, frame.y);
    let (mut right, mut bottom) = (frame.x + frame.w, frame.y + frame.h);
    let mut guides = Vec::new();
    if handle.moves_left()
        && let Some(line) = near(&down, left).filter(|line| right - line >= MIN_SIDE)
    {
        left = line;
        guides.push(Guide::Down(line));
    }
    if handle.moves_right()
        && let Some(line) = near(&down, right).filter(|line| line - left >= MIN_SIDE)
    {
        right = line;
        guides.push(Guide::Down(line));
    }
    if handle.moves_top()
        && let Some(line) = near(&across, top).filter(|line| bottom - line >= MIN_SIDE)
    {
        top = line;
        guides.push(Guide::Across(line));
    }
    if handle.moves_bottom()
        && let Some(line) = near(&across, bottom).filter(|line| line - top >= MIN_SIDE)
    {
        bottom = line;
        guides.push(Guide::Across(line));
    }
    (SlideRect { x: left, y: top, w: right - left, h: bottom - top }, guides)
}

/// What a drag on the canvas is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drag {
    Move {
        id: Uuid,
        from: SlideRect,
        start: (f32, f32),
    },
    Resize {
        id: Uuid,
        handle: Handle,
        from: SlideRect,
        start: (f32, f32),
    },
    /// Dragging out a rectangle from empty slide: everything it touches is selected.
    Select {
        start: (f32, f32),
    },
}

/// What a shape is called (its key and its English), for the Add menus and a new shape's name.
fn shape_words(shape: sp_model::Shape) -> (&'static str, &'static str) {
    use sp_model::Shape;
    match shape {
        Shape::RoundedRect => tk("editor.shape.rounded_rect", "Rounded Rect"),
        Shape::Rectangle => tk("editor.shape.rectangle", "Rectangle"),
        Shape::Ellipse => tk("editor.shape.ellipse", "Ellipse"),
        Shape::Triangle => tk("editor.shape.triangle", "Triangle"),
        Shape::RightTriangle => tk("editor.shape.right_triangle", "Right Triangle"),
        Shape::Rhombus => tk("editor.shape.rhombus", "Rhombus"),
        Shape::Polygon => tk("editor.shape.polygon", "Polygon"),
        Shape::Star => tk("editor.shape.star", "Star"),
        Shape::DoubleArrow => tk("editor.shape.double_arrow", "Double Arrow"),
        Shape::Arrow => tk("editor.shape.arrow", "Arrow"),
    }
}

/// A shape's name in the language set, for the Add menus (sp-model keeps the English one).
pub fn shape_name(shape: sp_model::Shape) -> &'static str {
    let (key, english) = shape_words(shape);
    t(key, english)
}

/// The words a new text box says, and a template's boxes in the Theme Editor: sample text, never
/// a song's words. Given in the language set when the box is made, and kept as given.
const SAMPLE_WORDS: (&str, &str) = tk("editor.sample_text", "Text");

/// What a new text box is named: "Text 2", numbered by its place on the slide.
const NEW_TEXT_NAME: (&str, &str) = tk("editor.new_text.name", "Text {number}");

/// The sample words in the language set (see [`SAMPLE_WORDS`]): what a new text box says, and
/// what a template's boxes say while it is edited (they keep no words of their own).
pub fn sample_words() -> &'static str {
    crate::i18n::tg(SAMPLE_WORDS.0, SAMPLE_WORDS.1)
}

/// Whether a box's words are still the app's sample words, in whichever language the app was in
/// when it gave them ("Text", "Texto"), rather than words of its own.
pub fn is_sample_words(text: &str) -> bool {
    crate::i18n::every_wording(SAMPLE_WORDS).any(|sample| sample == text)
}

/// Whether `name` is the name the app gave a new text box ("Text 2", "Texto 2"), in any of its
/// languages, rather than one a church gave it.
pub fn is_new_text_name(name: &str) -> bool {
    crate::i18n::every_wording(NEW_TEXT_NAME).any(|numbered| {
        numbered.split_once("{number}").is_some_and(|(before, after)| {
            name.strip_prefix(before)
                .and_then(|rest| rest.strip_suffix(after))
                .is_some_and(|number| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
        })
    })
}

/// The boxes for words a template's slides fill, in the order its Add toolbar offers them: the
/// main language, the translation, and a Bible verse's reference and its translation's.
pub fn word_roles() -> [sp_model::Role; 4] {
    use sp_model::Role;
    [Role::primary(), Role::translation(), Role::reference(), Role::translation_reference()]
}

/// What the window calls each of the boxes in [`word_roles`], in their order.
const WORD_ROLE_NAMES: [(&str, &str); 4] = [
    tk("editor.role.main", "Main"),
    tk("editor.role.translation", "Translation"),
    tk("editor.role.reference", "Reference"),
    tk("editor.role.translation_reference", "Translation reference"),
];

/// What a box's role is called in the window: the built-in roles (the main language, the
/// translation, a Bible verse's reference and its translation's) in the language set, any other
/// by its own name. sp-model keeps the role itself, and its English label for files and the
/// command line ([`sp_model::Role::label`]). A role of a template's own whose name is what the
/// window calls one of the built-in ones (a copy of the Main box pasted while the template had
/// it) says it is a box of its own, so it never looks like the one the app fills.
pub fn role_label(role: &sp_model::Role) -> String {
    if let Some(at) = word_roles().iter().position(|have| have == role) {
        let (key, english) = WORD_ROLE_NAMES[at];
        return t(key, english).to_owned();
    }
    let label = role.label();
    if word_role_named(&label).is_some() {
        return tf("editor.role.own_box", "{name} (own box)", &[("name", &label)]);
    }
    label
}

/// The built-in role a box's name stands for: one the window calls one of [`word_roles`] in
/// any of the app's languages ("Main", "Principal", "Основной"…), whatever its capitals and the
/// spaces around it.
pub fn word_role_named(name: &str) -> Option<sp_model::Role> {
    let name = name.trim().to_lowercase();
    word_roles()
        .into_iter()
        .zip(WORD_ROLE_NAMES)
        .find(|(_, words)| crate::i18n::every_wording(*words).any(|said| said.to_lowercase() == name))
        .map(|(role, _)| role)
}

/// Whether an object of a template's slide is one of its boxes for a slide's words: a text box
/// with a role. One with none is the template's fixed text
/// ([`sp_model::ThemeTemplate::is_fixed_text`]), kept with its shapes and pictures.
pub fn is_words_box(object: &Object) -> bool {
    is_text(object) && object.role.is_some()
}

/// What a text box of a template holds, as its tag on the canvas and the Holds menu say it: its
/// role's name ([`role_label`]), or that it is fixed text; for linked text, which is neither,
/// what it shows (Clock, Song Title…).
pub fn holds_label(object: &Object) -> String {
    match object.link.filter(|_| object.is_linked_text()) {
        Some(link) => crate::inspector::link_name(link).to_owned(),
        None => object.role.as_ref().map_or_else(|| fixed_text_label().to_owned(), role_label),
    }
}

/// The box of a template that this object of its slide is, if it is one for a slide's words.
fn words_box_of<'a>(template: &'a sp_model::ThemeTemplate, object: &Object) -> Option<&'a sp_model::BoxStyle> {
    let role = object.role.as_ref().filter(|_| is_text(object) && !object.is_linked_text())?;
    template.style_for(role)
}

/// What the window calls a template's text box that holds no slide's words.
pub fn fixed_text_label() -> &'static str {
    t("editor.role.fixed_text", "Fixed text")
}

/// A theme's template remade from a draft of it, as the Theme Editor remakes it after each
/// change (and `object …` after each of its changes): `before` is the draft's slide before the
/// change.
pub fn template_from_draft(
    template: &sp_model::ThemeTemplate,
    before: &Slide,
    draft: &mut EditDraft,
) -> sp_model::ThemeTemplate {
    // What a box added in the editor holds is settled once, here, and never from its name: Main
    // or Reference when the template has room, or else fixed text. Undo and Redo put back what
    // was, settled as it was then.
    let stepped = draft.stepped;
    if !stepped {
        settle_boxes(template, before, &mut draft.slide);
    }
    // A layout's shapes, pictures, videos and fixed text are drawn behind the words on its
    // slides or in front of them, so the editor keeps each behind all its boxes for words or in
    // front of them all; a new one starts behind them, but for fixed text, which starts in front
    // (behind them it could not be picked on the slide). Undo and Redo put back what was.
    let known: Vec<Uuid> = template.objects.iter().map(|object| object.id).collect();
    let fixed_text: Vec<Uuid> = draft
        .slide
        .objects
        .iter()
        .filter(|object| sp_model::ThemeTemplate::is_fixed_text(object))
        .map(|object| object.id)
        .collect();
    draft.keep_layers(|id| !stepped && !known.contains(&id) && !fixed_text.contains(&id));
    let mut now = template.with_slide(&draft.slide);
    // A size smaller than a box's least size takes that down with it; a bigger one, or a step back,
    // gives it back.
    for object in &draft.slide.objects {
        let Some(role) = object.role.as_ref().filter(|_| is_text(object) && !object.is_linked_text()) else { continue };
        let Some(look) = now.boxes.iter_mut().find(|look| look.role == *role) else { continue };
        match draft.least_sizes.iter().find(|(id, _)| *id == object.id) {
            Some((_, least)) => look.min_size = least.min(look.size),
            None => draft.least_sizes.push((object.id, look.min_size)),
        }
    }
    // Each text box keeps its whole look on the draft, as the template opens. A change leaves only
    // what differs from the template as it was; the template has just taken that change, so an
    // Undo step holding only the difference would give back nothing else.
    for object in &mut draft.slide.objects {
        let look = match object.role.as_ref().filter(|_| !object.is_linked_text()) {
            Some(role) => now.style_for(role).map(TextStyle::all),
            None => now.objects.iter().find(|kept| kept.id == object.id).and_then(Object::text_style).cloned(),
        };
        if let (Some(look), Some(style)) = (look, object.text_style_mut()) {
            *style = look;
        }
    }
    now
}

/// Settles what the text boxes of a template's slide hold after a change in the Theme Editor,
/// `before` being the slide as it was. No role is ever made from a box's name.
///
/// - A box that is new (added by the text tool, the menu bar, a paste, Duplicate or a drop)
///   keeps the role it came with when no other box has it (one chosen in the Add toolbar, a
///   pasted box's own). Otherwise it takes the first that is free of those a new box of the
///   template holds ([`sp_model::ThemeTemplate::new_box_roles`]: Main, then Reference on a
///   Bible template), or, when none is free, it is fixed text: no role.
/// - A box made fixed text (new, or by the Holds menu) carries its whole look from then on, so
///   it never changes with the box it took its look from.
/// - A box the Holds menu gave a role, having been fixed text among the shapes and pictures,
///   goes among the boxes for words (just behind the first, or last when it is the only one),
///   so nothing else changes sides of the words.
///
/// A box that was there before and has no role stays fixed text: it is never given one here.
pub fn settle_boxes(template: &sp_model::ThemeTemplate, before: &Slide, slide: &mut Slide) {
    let was = |id: Uuid| before.objects.iter().find(|object| object.id == id);
    let mut taken: Vec<sp_model::Role> =
        slide.objects.iter().filter(|object| was(object.id).is_some()).filter_map(|o| o.role.clone()).collect();
    // First, each new box whose own role is free keeps it; only then do the others choose.
    let mut kept = Vec::new();
    for object in slide.objects.iter().filter(|object| is_text(object) && was(object.id).is_none()) {
        if let Some(role) = object.role.as_ref().filter(|role| !taken.contains(role)) {
            taken.push(role.clone());
            kept.push(object.id);
        }
    }
    let mut became_boxes = Vec::new();
    for object in slide.objects.iter_mut().filter(|object| is_text(object)) {
        // The role its look was drawn by until now, for a box that becomes fixed text.
        let mut look_of = None;
        match was(object.id) {
            None if kept.contains(&object.id) => {}
            None => {
                look_of = object.role.take();
                object.role = template.new_box_roles().find(|role| !taken.contains(role));
                taken.extend(object.role.clone());
            }
            Some(old) if old.role.is_some() && object.role.is_none() => look_of = old.role.clone(),
            Some(old) if old.role.is_none() && object.role.is_some() => became_boxes.push(object.id),
            Some(_) => {}
        }
        if object.role.is_none()
            && let ObjectKind::Text { text, style, spans, paragraphs } = &mut object.kind
        {
            if look_of.is_some() && is_sample_words(text) {
                text.clear();
                spans.clear();
                paragraphs.clear();
            }
            if let Some(look) = template.text_style(look_of.as_ref(), style) {
                *style = TextStyle::all(&look);
            }
        }
    }
    for id in became_boxes {
        let Some(from) = slide.objects.iter().position(|object| object.id == id) else { continue };
        let object = slide.objects.remove(from);
        let to = slide.objects.iter().position(is_words_box).unwrap_or(slide.objects.len());
        slide.objects.insert(to, object);
    }
}

/// Gives empty boxes a placeholder in the Theme Editor's canvas copy of the slide.
pub fn theme_canvas_samples(slide: &mut Slide) {
    for object in &mut slide.objects {
        if object.link.is_none() && object.as_text() == Some("") {
            object.set_text(sample_words());
        }
    }
}

/// What an object is called where its name is shown as it is (the Theme Editor's and stage
/// layouts' Objects lists, a name being retyped, the Box tab's name): a box still named after
/// its role, as a template's boxes are ([`sp_model::ThemeTemplate::as_slide`]), is called what
/// its role is called in the language set.
pub fn object_name(object: &sp_model::Object) -> String {
    match &object.role {
        Some(role) if object.name == role.label() => role_label(role),
        _ => object.name.clone(),
    }
}

/// The name an object is given when `typed` is typed for it: typed as its role is called in the
/// window, it keeps its role's own label, which tells a template the box has no name of its
/// own ([`sp_model::ThemeTemplate::with_slide`]), so no translation is ever saved as a name.
pub fn typed_object_name(object: &sp_model::Object, typed: &str) -> String {
    match &object.role {
        Some(role) if typed == role_label(role) => role.label(),
        _ => typed.to_owned(),
    }
}

/// A number for each draft made, so a change of draft can be told from the same one.
fn next_draft_serial() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// The slide being edited: a working copy, what is selected, and the changes that can be undone.
#[derive(Clone, Debug)]
pub struct EditDraft {
    /// Different for every draft made: opening another slide, or the same one again, makes a
    /// new one.
    pub serial: u64,
    pub at: SlideRef,
    pub slide: Slide,
    pub selected: Option<Uuid>,
    /// Other objects selected along with `selected`, by Shift or Command click. The first one
    /// selected stays the one the inspector shows.
    pub also: Vec<Uuid>,
    /// Where the other selected objects were when a drag began, so they move with it.
    drag_others: Vec<(Uuid, SlideRect)>,
    /// The rectangle being dragged out to select with, as two opposite corners, for the canvas
    /// to draw; and where every object was, and what was selected, when it began.
    pub marquee: Option<((f32, f32), (f32, f32))>,
    marquee_frames: Vec<(Uuid, SlideRect)>,
    marquee_kept: Vec<Uuid>,
    /// The lines a dragged object is lined up with right now, for the canvas to draw.
    pub guides: Vec<Guide>,
    /// True while the grid shows: its lines pull boxes being moved or resized.
    pub grid: bool,
    /// The object being renamed in the Objects list, and the name as typed so far.
    pub renaming: Option<(Uuid, String)>,
    /// The text object whose words are being typed on the slide itself, and whether that has
    /// only just begun (so its field can take the keyboard once).
    pub typing: Option<Uuid>,
    pub typing_started: bool,
    /// The characters selected in the field being typed in (start, end; start is before end),
    /// kept while the field has the keyboard, so a control in the inspector can style them
    /// after it has taken the keyboard away. Empty or none: no words are selected.
    pub typing_range: Option<(usize, usize)>,
    /// Set when the field being typed in should take the keyboard back, and the selection with
    /// it, as after a control in the inspector was used.
    pub typing_refocus: bool,
    /// The caret among the words being typed, and the end the selection began at
    /// (`typing_range` is its two ends in order, for the inspector).
    pub typing_caret: crate::type_on_slide::Caret,
    /// The words of the box when typing in it began, with their looks and their lines', for Escape.
    pub typing_backup: Option<KeptWords>,
    pub drag: Option<Drag>,
    undo: Vec<Slide>,
    redo: Vec<Slide>,
    /// When the last change was recorded for undo, so a run of typing or nudging is one step.
    last_recorded: f64,
    /// Set when undo or redo has just changed the slide, so that change is not itself
    /// recorded as something to undo.
    pub stepped: bool,
    /// True where several objects may share a role, as on a stage layout (two clocks): a copy
    /// keeps its original's. Elsewhere a copy belongs to no theme box.
    pub keeps_roles: bool,
    /// True on a theme's layout ([`EditDraft::of_template`]): its shapes, pictures and videos are
    /// either behind all its text boxes or in front of them all, as its slides draw them (the
    /// words there are the slide's own), so they move past the text boxes all at once, and a text
    /// box stays among the text boxes.
    pub layered: bool,
    /// On a theme's layout, the least size each text box shrinks its words to, by the box's id, as it
    /// was before a smaller size chosen here took it down: a size taken back gives it back.
    least_sizes: Vec<(Uuid, f32)>,
}

/// What a look set for the whole box means for the words: a setting the controls changed from
/// what they showed is the box's now, and every word takes it.
pub fn apply_to_whole_box(
    spans: &mut Vec<sp_model::TextSpan>,
    length: usize,
    shown: &sp_model::BoxStyle,
    target: &sp_model::BoxStyle,
    look: &mut sp_model::BoxStyle,
) {
    use sp_model::clear_in_spans as clear;
    if target.font_family != shown.font_family {
        look.font_family.clone_from(&target.font_family);
        clear(spans, length, |s| s.font_family = None);
    }
    if target.size != shown.size {
        look.size = target.size;
        clear(spans, length, |s| s.size = None);
    }
    if target.weight != shown.weight {
        look.weight = target.weight;
        clear(spans, length, |s| s.weight = None);
    }
    if target.italic != shown.italic {
        look.italic = target.italic;
        clear(spans, length, |s| s.italic = None);
    }
    if target.underline != shown.underline {
        look.underline = target.underline;
        clear(spans, length, |s| s.underline = None);
    }
    if target.strike != shown.strike {
        look.strike = target.strike;
        clear(spans, length, |s| s.strike = None);
    }
    if target.fill != shown.fill {
        look.fill = target.fill;
        clear(spans, length, |s| s.fill = None);
    }
}

/// The words of a box, with their looks and their lines'.
pub type KeptWords = (String, Vec<sp_model::TextSpan>, Vec<sp_model::ParagraphStyle>);

pub fn kept_words(object: &Object) -> KeptWords {
    (object.as_text().unwrap_or_default().to_owned(), object.spans().to_vec(), object.paragraphs().to_vec())
}

/// A change made to the whole box: the settings it changed are no longer set word by word, so
/// they are taken out of every span.
pub fn clear_spans_for_changes(
    spans: &mut Vec<sp_model::TextSpan>,
    length: usize,
    before: &sp_model::BoxStyle,
    after: &sp_model::BoxStyle,
) {
    use sp_model::clear_in_spans as clear;
    if spans.is_empty() {
        return;
    }
    if after.font_family != before.font_family {
        clear(spans, length, |s| s.font_family = None);
    }
    if after.size != before.size {
        clear(spans, length, |s| s.size = None);
    }
    if after.weight != before.weight {
        clear(spans, length, |s| s.weight = None);
    }
    if after.italic != before.italic {
        clear(spans, length, |s| s.italic = None);
    }
    if after.underline != before.underline {
        clear(spans, length, |s| s.underline = None);
    }
    if after.strike != before.strike {
        clear(spans, length, |s| s.strike = None);
    }
    if after.fill != before.fill {
        clear(spans, length, |s| s.fill = None);
    }
}

/// What was chosen in the inspector in one frame, also where the box it shows had it already: with
/// several boxes picked, the others take it all the same ([`EditDraft::share_change`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chosen {
    /// The look of the words as the inspector has it, when one of these controls may have set it.
    pub look: Option<sp_model::BoxStyle>,
    /// The controls used, by the names the inspector's controls have (their salts).
    pub controls: Vec<String>,
}

impl Chosen {
    /// Gives another box's words what was chosen for them, and nothing beside it: the colour of a
    /// shadow, or where a gradient runs to, only to a box that has one.
    fn give_look(&self, look: &mut sp_model::BoxStyle) {
        let Some(now) = &self.look else { return };
        for control in &self.controls {
            match control.as_str() {
                "font family" => look.font_family.clone_from(&now.font_family),
                "font weight" => look.weight = now.weight,
                "text colour" => look.fill = now.fill,
                "text gradient kind" if !now.gradient.on() || look.gradient.on() => {
                    look.gradient.kind = now.gradient.kind;
                }
                "text gradient" if look.gradient.on() => look.gradient.to = now.gradient.to,
                "align" => look.align = now.align,
                "align down" => look.valign = now.valign,
                "text outline" => look.outline_color = now.outline_color,
                "text shadow" if look.shadow => look.shadow_look.color = now.shadow_look.color,
                "scaling" => look.scaling = now.scaling,
                "caps" => look.caps = now.caps,
                "line transform" => look.line_transform = now.line_transform,
                "list" => look.list = now.list,
                "scroll" => look.scroll = now.scroll,
                "band" => {
                    look.line_fill.on = now.line_fill.on;
                    if now.line_fill.on {
                        look.line_fill.color = now.line_fill.color;
                    }
                }
                "line fill" if look.line_fill.on => look.line_fill.full_width = now.line_fill.full_width,
                _ => {}
            }
        }
    }

    /// The same for a box's gradient, which the first box has as `now`: its kind, or the colour it
    /// runs to.
    fn give_gradient(&self, now: Option<&sp_model::Gradient>, gradient: &mut Option<sp_model::Gradient>) {
        let kind = self.used(&["fill gradient kind"]);
        match (now, gradient.as_mut()) {
            (Some(now), Some(gradient)) => {
                if kind {
                    gradient.kind = now.kind;
                }
                if self.used(&["fill gradient"]) {
                    gradient.to = now.to;
                }
            }
            (None, Some(_)) if kind => *gradient = None,
            _ => {}
        }
    }

    /// The same for how a box comes on or goes off: its effect, its side and when it starts, by the
    /// names of those three lists.
    fn give_build(
        &self,
        [effect, side, start]: [&str; 3],
        now: Option<sp_model::Build>,
        build: &mut Option<sp_model::Build>,
    ) {
        match (now, build.as_mut()) {
            (Some(now), Some(build)) => {
                if self.used(&[effect]) {
                    build.effect = now.effect;
                }
                if self.used(&[side]) {
                    build.direction = now.direction;
                }
                if self.used(&[start]) {
                    build.on_click = now.on_click;
                }
            }
            (None, Some(_)) if self.used(&[effect]) => *build = None,
            _ => {}
        }
    }

    /// What was chosen of the settings a box's lines may have for themselves.
    fn whole_box(&self) -> WholeBox {
        WholeBox {
            align: self.used(&["align"]),
            list: self.used(&["list"]),
            line_height: self.used(&["line height"]),
            spacing: self.used(&["paragraph spacing"]),
            color: self.look.is_some() && self.used(&["text colour"]),
        }
    }

    /// Whether one of these controls was used.
    fn used(&self, controls: &[&str]) -> bool {
        self.controls.iter().any(|control| controls.contains(&control.as_str()))
    }
}

/// Puts a picture or a video on a slide, just above its background and under everything else
/// ([`Slide::over_the_background`]). Returns its id.
pub fn put_picture(slide: &mut Slide, picture: &crate::images::Imported) -> Uuid {
    let object = picture.object();
    let id = object.id;
    let at = slide.over_the_background();
    slide.objects.insert(at, object);
    id
}

/// Whether the slide has this box, and it is a picture's or a video's.
pub fn is_picture_box(slide: &Slide, id: Uuid) -> bool {
    slide.objects.iter().any(|object| object.id == id && matches!(object.kind, ObjectKind::Image { .. }))
}

/// Changes the media in one box of a slide, leaving its frame and look as they were. False when the
/// slide has no such box, or it shows that already.
pub fn change_picture(slide: &mut Slide, id: Uuid, picture: &crate::images::Imported) -> bool {
    let Some(object) = slide.objects.iter_mut().find(|object| object.id == id) else { return false };
    let ObjectKind::Image { file, file_name, .. } = &mut object.kind else { return false };
    if *file == picture.file && *file_name == picture.file_name {
        return false;
    }
    file.clone_from(&picture.file);
    file_name.clone_from(&picture.file_name);
    true
}

impl EditDraft {
    /// Starts editing a slide of the show.
    pub fn of(show: &Show, at: SlideRef) -> Option<EditDraft> {
        let (_, slide) = show.presentations().get(at.presentation)?.slide(at.slide)?;
        Some(EditDraft {
            at,
            slide: slide.clone(),
            selected: None,
            also: Vec::new(),
            drag_others: Vec::new(),
            marquee: None,
            marquee_frames: Vec::new(),
            marquee_kept: Vec::new(),
            guides: Vec::new(),
            grid: false,
            renaming: None,
            typing: None,
            typing_started: false,
            typing_range: None,
            typing_refocus: false,
            typing_caret: crate::type_on_slide::Caret::default(),
            typing_backup: None,
            drag: None,
            undo: Vec::new(),
            serial: next_draft_serial(),
            redo: Vec::new(),
            last_recorded: f64::NEG_INFINITY,
            stepped: false,
            keeps_roles: false,
            layered: false,
            least_sizes: Vec::new(),
        })
    }

    /// A draft of a slide that belongs to no song, such as one of a theme's layouts. `which`
    /// tells such drafts apart.
    pub fn of_slide(slide: Slide, which: usize) -> EditDraft {
        EditDraft {
            at: SlideRef { presentation: usize::MAX, slide: which },
            slide,
            selected: None,
            also: Vec::new(),
            drag_others: Vec::new(),
            marquee: None,
            marquee_frames: Vec::new(),
            marquee_kept: Vec::new(),
            guides: Vec::new(),
            grid: false,
            renaming: None,
            typing: None,
            typing_started: false,
            typing_range: None,
            typing_refocus: false,
            typing_caret: crate::type_on_slide::Caret::default(),
            typing_backup: None,
            drag: None,
            undo: Vec::new(),
            serial: next_draft_serial(),
            redo: Vec::new(),
            last_recorded: f64::NEG_INFINITY,
            stepped: false,
            keeps_roles: false,
            layered: false,
            least_sizes: Vec::new(),
        }
    }

    /// A draft of one of a theme's layouts, as the Theme Editor works on it (see `layered`).
    pub fn of_template(template: &sp_model::ThemeTemplate, which: usize) -> EditDraft {
        let slide = template.as_slide(sample_words());
        let least = |object: &Object| Some((object.id, words_box_of(template, object)?.min_size));
        let least_sizes = slide.objects.iter().filter_map(least).collect();
        EditDraft { layered: true, least_sizes, ..EditDraft::of_slide(slide, which) }
    }

    /// Testing aid (`SOFTPRESENTER_TYPING_IN`): the first time the draft has a box of words called
    /// `name`, begins typing in it with its third to fifth characters selected, as a person would
    /// with the pointer. What is typed in, and of how many objects, when that isn't what was
    /// `said` last. Never begun again, so a draft that lost the typing says so.
    pub fn typing_aid(&mut self, name: &str, said: &mut Option<String>) -> Option<String> {
        let words = self.slide.objects.iter().find(|object| object.name == name && object.as_text().is_some())?.id;
        if said.is_none() {
            self.select_only(Some(words));
            self.typing = Some(words);
            self.typing_caret = crate::type_on_slide::Caret::select(2, 5);
            self.typing_range = Some((2, 5));
        }
        let typing = match (self.typing == Some(words), self.typing_range) {
            (true, Some((from, to))) => format!("typing in {name}, {from} to {to} selected"),
            (true, None) => format!("typing in {name}"),
            (false, _) => format!("not typing in {name}"),
        };
        let now = format!("{typing}, of {} objects", self.slide.objects.len());
        (said.as_ref() != Some(&now)).then(|| said.insert(now).clone())
    }

    /// This draft, made again of what a command from outside the editor has just changed, going on
    /// from `was`, the draft the editor had open on it: the objects picked stay picked, words
    /// being typed stay the box's that is typed in, with the caret and the selection where they
    /// were, and so does a name being typed in the Objects list, as long as the object is still
    /// there. Escape puts back the words as they were when typing began, or as the command left
    /// them if it changed that box's words.
    pub fn going_on(mut self, was: &EditDraft) -> EditDraft {
        let there = |slide: &Slide, id: Uuid| slide.objects.iter().any(|object| object.id == id);
        if self.at != was.at {
            return self;
        }
        // A template's boxes for words are made anew with each draft of it: each is the box of
        // its role.
        if self.layered {
            for object in self.slide.objects.iter_mut().filter(|object| is_words_box(object)) {
                if let Some(old) = was.slide.objects.iter().find(|old| is_words_box(old) && old.role == object.role) {
                    let size = object.text_style().and_then(|style| style.size);
                    let had = was.least_sizes.iter().find(|(id, _)| *id == old.id).map(|(_, least)| *least);
                    if let Some((id, least)) = self.least_sizes.iter_mut().find(|(id, _)| *id == object.id) {
                        *id = old.id;
                        // At its size, it is there because the size took it down.
                        if let Some(had) = had.filter(|_| size == Some(*least)) {
                            *least = least.max(had);
                        }
                    }
                    object.id = old.id;
                }
            }
        }
        // Picked still: with nothing picked, the next Escape would clear the screens.
        self.selected = was.selected.filter(|id| there(&self.slide, *id));
        self.also = was.also.iter().copied().filter(|id| there(&self.slide, *id)).collect();
        let typing = was.typing.filter(|id| there(&self.slide, *id));
        self.renaming = was.renaming.clone().filter(|(id, _)| there(&self.slide, *id));
        if let Some(id) = typing {
            let words = |slide: &Slide| {
                let object = slide.objects.iter().find(|object| object.id == id);
                object.map(kept_words)
            };
            let (now, before) = (words(&self.slide), words(&was.slide));
            let same = now.as_ref().map(|(text, ..)| text) == before.as_ref().map(|(text, ..)| text);
            self.typing = Some(id);
            self.typing_started = was.typing_started;
            self.typing_refocus = was.typing_refocus;
            self.typing_range = was.typing_range;
            self.typing_caret = was.typing_caret.clone();
            if !same {
                self.typing_caret.composing = None;
            }
            self.typing_backup = if now == before { was.typing_backup.clone() } else { now };
        }
        self
    }

    /// This draft once its song's slides were changed from outside the editor, as
    /// [`EditDraft::as_in_song`] makes it: a change of its own, so there is nothing to redo.
    pub fn after_song_changed(&self, show: &Show) -> Option<EditDraft> {
        let mut now = self.as_in_song(show)?;
        now.redo.clear();
        Some(now)
    }

    /// Lets go of what can be undone and redone here.
    pub fn forget_steps(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    /// This draft with its slide as its song has it now (`show`): the same slide, found by its id
    /// wherever it now is, with what is typed, picked and can be undone and redone kept. `None`
    /// when the song no longer has the slide. The next letters typed are an undo step of their
    /// own, as the song's change comes between.
    pub fn as_in_song(&self, show: &Show) -> Option<EditDraft> {
        let song = show.presentations().get(self.at.presentation)?;
        let (slide, same) = crate::home::edited_slide_place(song, self.slide.id, self.at.slide)?;
        if !same {
            return None;
        }
        let was = EditDraft { at: SlideRef { slide, ..self.at }, ..self.clone() };
        let now = EditDraft::of(show, was.at)?;
        // Nothing on the slide changed: the editor stays just as it is, a drag under way too.
        let mut now = if now.slide.objects == was.slide.objects {
            EditDraft { slide: now.slide, ..was }
        } else {
            // The same serial: it is the same slide's draft, so its undo steps stay in the order.
            let (undo, redo, serial, grid) = (was.undo.clone(), was.redo.clone(), was.serial, was.grid);
            EditDraft { undo, redo, serial, grid, ..now.going_on(&was) }
        };
        now.break_run();
        Some(now)
    }

    pub fn selected_object(&self) -> Option<&Object> {
        let id = self.selected?;
        self.slide.objects.iter().find(|o| o.id == id)
    }

    pub fn selected_object_mut(&mut self) -> Option<&mut Object> {
        let id = self.selected?;
        self.slide.objects.iter_mut().find(|o| o.id == id)
    }

    /// Remembers the slide as it is now, so the change about to be made can be undone.
    pub fn record(&mut self) {
        self.record_slide(self.slide.clone());
    }

    /// Remembers an earlier state of the slide as one undo step.
    pub fn record_slide(&mut self, before: Slide) {
        if self.undo.last() == Some(&before) {
            return;
        }
        self.undo.push(before);
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Like [`record_slide`](Self::record_slide), but changes that follow each other within
    /// a second count as one step, so typing a word is undone as a word and not letter by letter.
    pub fn record_run(&mut self, before: Slide, now: f64) {
        if now - self.last_recorded > 1.0 {
            self.record_slide(before);
        }
        self.last_recorded = now;
    }

    /// How many steps the draft can undo.
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Whether undoing or redoing a change of the draft can bring back an object that shows this file.
    pub fn steps_show_file(&self, path: &std::path::Path) -> bool {
        self.undo.iter().chain(&self.redo).any(|slide| crate::images::on_slide(slide, path))
    }

    pub fn clear_redo(&mut self) {
        self.redo.clear();
    }

    /// Goes back one step. Returns true if anything changed.
    pub fn undo(&mut self) -> bool {
        let Some(earlier) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(&mut self.slide, earlier));
        self.after_history();
        true
    }

    /// Goes forward one step again. Returns true if anything changed.
    pub fn redo(&mut self) -> bool {
        let Some(later) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(&mut self.slide, later));
        self.after_history();
        true
    }

    fn after_history(&mut self) {
        self.stepped = true;
        self.drag = None;
        self.last_recorded = f64::NEG_INFINITY;
        if self.selected_object().is_none() {
            self.selected = None;
        }
    }

    /// Adds a text object in the middle of the slide, on top, and selects it. Its name and its
    /// sample words are given in the language set. In a template the canvas supplies the
    /// sample, so an empty fixed text box keeps no words.
    pub fn add_text(&mut self) {
        self.record();
        // Three quarters of the slide, in the middle.
        let (w, h) = (SLIDE_WIDTH * 0.75, SLIDE_HEIGHT * 0.75);
        let number = self.slide.objects.len() + 1;
        let object = Object {
            id: Uuid::new_v4(),
            name: tgf(NEW_TEXT_NAME.0, NEW_TEXT_NAME.1, &[("number", &number.to_string())]),
            role: None,
            frame: Some(SlideRect { x: (SLIDE_WIDTH - w) / 2.0, y: (SLIDE_HEIGHT - h) / 2.0, w, h }),
            rotation: 0.0,
            opacity: 1.0,
            hidden: false,
            locked: false,
            fill: None,
            stroke: None,
            line_look: None,
            outline: None,
            words_along: None,
            shadow: None,
            flip_h: false,
            flip_v: false,
            build_in: None,
            build_out: None,
            moments: Vec::new(),
            cut: None,
            link: None,
            value_links: None,
            shows: sp_model::StageShows::default(),
            gradient: None,
            shown_paragraphs: None,
            moving_paragraphs: Vec::new(),
            kind: ObjectKind::Text {
                text: if self.layered { String::new() } else { sample_words().to_owned() },
                style: TextStyle::default(),
                spans: Vec::new(),
                paragraphs: Vec::new(),
            },
        };
        self.selected = Some(object.id);
        self.slide.objects.push(object);
    }

    /// Adds a shape in the middle of the slide, in front of everything, and selects it.
    pub fn add_shape(&mut self, shape: sp_model::Shape) {
        self.record();
        let mut object = Object::shape(shape);
        let same = self
            .slide
            .objects
            .iter()
            .filter(|o| matches!(o.kind, ObjectKind::Shape { shape: s, .. } if s == shape))
            .count();
        // Named in the language set, and kept: sp-model names it in English.
        let (key, english) = shape_words(shape);
        let named = tg(key, english);
        object.name = if same > 0 {
            tgf("editor.shape.numbered", "{shape} {n}", &[("shape", named), ("n", &(same + 1).to_string())])
        } else {
            named.to_owned()
        };
        self.selected = Some(object.id);
        self.also.clear();
        self.slide.objects.push(object);
    }

    /// Puts a picture or a video on the slide, selected, just above its background (pictures,
    /// videos or a full-slide fill at the bottom of its layers), under everything else
    /// ([`Slide::over_the_background`]).
    pub fn add_image(&mut self, picture: &crate::images::Imported) {
        self.record();
        self.selected = Some(put_picture(&mut self.slide, picture));
        self.also.clear();
    }

    /// Puts an object on the slide, in front of everything, selected.
    pub fn add(&mut self, object: Object) {
        self.record();
        self.selected = Some(object.id);
        self.also.clear();
        self.slide.objects.push(object);
    }

    /// Puts a web page box on the slide, over the whole of it (as [`Object::web`] makes it) and
    /// under its words ([`Slide::under_the_words`]), selected, its address to be typed.
    pub fn add_web(&mut self) {
        self.record();
        let same = self.slide.objects.iter().filter(|o| matches!(o.kind, ObjectKind::Web { .. })).count();
        let mut object = Object::web(String::new());
        object.name = if same > 0 {
            tgf("editor.web.numbered", "Web page {n}", &[("n", &(same + 1).to_string())])
        } else {
            tg("editor.web.name", "Web page").to_owned()
        };
        self.selected = Some(object.id);
        self.also.clear();
        let at = self.slide.under_the_words();
        self.slide.objects.insert(at, object);
    }

    /// Puts an NDI source box on the slide, over the whole of it (as [`Object::ndi`] makes it)
    /// and under its words, selected, its source to be chosen.
    pub fn add_ndi(&mut self) {
        self.record();
        let same = self.slide.objects.iter().filter(|o| matches!(o.kind, ObjectKind::Ndi { .. })).count();
        let mut object = Object::ndi(String::new());
        object.name = if same > 0 {
            tgf("editor.ndi.numbered", "NDI source {n}", &[("n", &(same + 1).to_string())])
        } else {
            tg("editor.ndi.name", "NDI source").to_owned()
        };
        self.selected = Some(object.id);
        self.also.clear();
        let at = self.slide.under_the_words();
        self.slide.objects.insert(at, object);
    }

    /// Puts an AirPlay box on the slide, over the whole of it (as [`Object::mirror`] makes it)
    /// and under its words, selected: whoever is showing their screen to this computer shows in
    /// it.
    pub fn add_mirror(&mut self) {
        self.record();
        let same = self.slide.objects.iter().filter(|o| matches!(o.kind, ObjectKind::Mirror { .. })).count();
        let mut object = Object::mirror();
        object.name = if same > 0 {
            tgf("editor.mirror.numbered", "AirPlay {n}", &[("n", &(same + 1).to_string())])
        } else {
            tg("editor.mirror.name", "AirPlay").to_owned()
        };
        self.selected = Some(object.id);
        self.also.clear();
        let at = self.slide.under_the_words();
        self.slide.objects.insert(at, object);
    }

    /// Every selected object: the first selected, then the rest.
    pub fn selection(&self) -> Vec<Uuid> {
        self.selected.into_iter().chain(self.also.iter().copied()).collect()
    }

    pub fn is_selected(&self, id: Uuid) -> bool {
        self.selected == Some(id) || self.also.contains(&id)
    }

    /// Selects one object and nothing else.
    pub fn select_only(&mut self, id: Option<Uuid>) {
        self.selected = id;
        self.also.clear();
    }

    /// Adds an object to the selection, or takes it out if it is already in. This is what a
    /// Shift or Command click does.
    pub fn toggle_selected(&mut self, id: Uuid) {
        if self.selected == Some(id) {
            // The next one selected becomes the one the inspector shows.
            self.selected = if self.also.is_empty() { None } else { Some(self.also.remove(0)) };
        } else if let Some(at) = self.also.iter().position(|have| *have == id) {
            self.also.remove(at);
        } else if self.selected.is_none() {
            self.selected = Some(id);
        } else {
            self.also.push(id);
        }
    }

    /// Selects every object on the slide that can be clicked.
    pub fn select_all(&mut self) {
        let mut ids = self.slide.objects.iter().filter(|o| !o.hidden && !o.locked).map(|o| o.id);
        self.selected = ids.next();
        self.also = ids.collect();
    }

    /// Removes every selected object. Returns true if there was one.
    pub fn delete_selected(&mut self) -> bool {
        let ids = self.selection();
        if !self.slide.objects.iter().any(|o| ids.contains(&o.id)) {
            return false;
        }
        self.record();
        self.slide.objects.retain(|o| !ids.contains(&o.id));
        self.select_only(None);
        self.drag = None;
        true
    }

    /// Copies of the selected objects, in their order on the slide, with their places written
    /// out so a copy lands where the original is even if the original followed the theme.
    pub fn copied(&self, theme: &Theme) -> Vec<Object> {
        let ids = self.selection();
        self.slide
            .objects
            .iter()
            .filter(|o| ids.contains(&o.id))
            .map(|o| Object { frame: Some(object_frame(&self.slide, o, theme)), ..o.clone() })
            .collect()
    }

    /// Duplicates objects a little down and right of where they were copied from.
    pub fn paste(&mut self, objects: &[Object]) {
        self.paste_at_offset(objects, PASTE_OFFSET);
    }

    /// Puts copies of the supported objects on the slide and selects them in one undo step.
    pub fn paste_at_offset(&mut self, objects: &[Object], offset: f32) -> bool {
        // A screen picture belongs on a stage layout: anywhere else it would show nothing.
        let keeps_roles = self.keeps_roles;
        let mut allowed =
            objects.iter().filter(|object| keeps_roles || !matches!(object.kind, ObjectKind::Screen { .. })).peekable();
        if allowed.peek().is_none() {
            return false;
        }
        self.record();
        let mut ids = Vec::new();
        for object in allowed {
            let mut copy = object.clone();
            copy.id = Uuid::new_v4();
            // A copy belongs to no theme box: two boxes with one role would fight over it. On
            // a theme's layout it keeps its role for now: the Theme Editor lets it hold the
            // same words when no box of the layout does, and settles it otherwise
            // (`settle_boxes`).
            if !self.keeps_roles && !self.layered {
                copy.role = None;
            }
            if let Some(frame) = copy.frame.as_mut() {
                frame.x += offset;
                frame.y += offset;
            }
            ids.push(copy.id);
            self.slide.objects.push(copy);
        }
        self.selected = ids.first().copied();
        self.also = ids.into_iter().skip(1).collect();
        true
    }

    /// Makes the change just made to the first selected object to every other selected one:
    /// the same change of look, of opacity, turn and fill, and the same move and change of
    /// size. `before` is the first selected object as it was. Words and names are not shared.
    /// What was `chosen` in the inspector goes to them all, also when the first had it already.
    pub fn share_change(&mut self, theme: &Theme, before: &Object, chosen: &Chosen) {
        let Some(after) = self.selected_object().cloned() else { return };
        if self.also.is_empty() || (after == *before && *chosen == Chosen::default()) {
            return;
        }
        let template = theme.template_for(&self.slide);
        let looks = |object: &Object| template?.text_style(object.role.as_ref(), object.text_style()?);
        let (look_before, look_after) = (looks(before), looks(&after));
        let (was, now) = (object_frame(&self.slide, before, theme), object_frame(&self.slide, &after, theme));
        let moved_by = (now.x - was.x, now.y - was.y, now.w - was.w, now.h - was.h);
        for id in self.also.clone() {
            let frame = self.slide.objects.iter().find(|o| o.id == id).map(|o| object_frame(&self.slide, o, theme));
            let Some(object) = self.slide.objects.iter_mut().find(|o| o.id == id) else { continue };
            if before.opacity != after.opacity {
                object.opacity = after.opacity;
            }
            if before.rotation != after.rotation {
                object.rotation = after.rotation;
            }
            if before.fill != after.fill || chosen.used(&["fill"]) {
                object.fill = after.fill;
            }
            // Of a line, a shadow, a gradient and a build, what was chosen though the first box had it
            // goes alone, and only to a box that has one.
            let colour = |object: &Object| object.stroke.map(|line| line.color);
            if object.stroke.is_some() && (chosen.used(&["box outline"]) || colour(before) != colour(&after)) {
                object.set_line_to_one_colour();
            }
            if before.stroke != after.stroke {
                object.set_stroke(after.stroke);
            } else if chosen.used(&["box outline"])
                && let (Some(line), Some(now)) = (object.stroke.as_mut(), after.stroke)
            {
                line.color = now.color;
            }
            if before.shadow != after.shadow {
                object.shadow = after.shadow;
            } else if chosen.used(&["box shadow"])
                && let (Some(shadow), Some(now)) = (object.shadow.as_mut(), after.shadow)
            {
                shadow.color = now.color;
            }
            if before.gradient != after.gradient {
                object.gradient.clone_from(&after.gradient);
            } else {
                chosen.give_gradient(after.gradient.as_ref(), &mut object.gradient);
            }
            if before.build_in != after.build_in {
                object.build_in = after.build_in;
            } else {
                let lists = ["build in", "build in side", "build in start"];
                chosen.give_build(lists, after.build_in, &mut object.build_in);
            }
            if before.build_out != after.build_out {
                object.build_out = after.build_out;
            } else {
                chosen.give_build(["build out", "build out side", ""], after.build_out, &mut object.build_out);
            }
            if chosen.used(&["which shape"])
                && before.kind == after.kind
                && let ObjectKind::Shape { shape, .. } = &after.kind
            {
                object.set_shape(*shape);
            }
            // What makes each the kind it is, where they are of one kind: which shape, how a
            // picture fits, an NDI source's settings.
            match (&before.kind, &after.kind, &mut object.kind) {
                (
                    ObjectKind::Shape { shape: was, corner: was_corner },
                    ObjectKind::Shape { shape: now, corner: now_corner },
                    ObjectKind::Shape { shape, corner },
                ) if was != now || was_corner != now_corner => {
                    // Another shape chosen from the list goes to every shape picked. A
                    // rectangle's corner goes to the other rectangles only, so a star picked
                    // with them stays a star: between the two rectangles, only the rounded one
                    // with no corner of its own can have come from the list alone (sharp is the
                    // plain rectangle whether the list or the corner made it so).
                    use sp_model::Shape::{Rectangle, RoundedRect};
                    let between_rectangles = was.is_rectangle() && now.is_rectangle();
                    let listed = chosen.used(&["which shape"])
                        || !between_rectangles
                        || (*was == Rectangle && *now == RoundedRect && now_corner.is_none());
                    if listed || (shape.is_rectangle() && object.outline.is_none()) {
                        (*shape, *corner) = (*now, *now_corner);
                        object.outline = None;
                    }
                }
                (
                    ObjectKind::Image { fit: was, .. },
                    ObjectKind::Image { fit: now, .. },
                    ObjectKind::Image { fit, .. },
                ) if was != now || chosen.used(&["picture fit"]) => {
                    *fit = *now;
                }
                (
                    ObjectKind::Mirror { scaling: was, sound: was_sound },
                    ObjectKind::Mirror { scaling: now, sound: now_sound },
                    ObjectKind::Mirror { scaling, sound },
                ) => {
                    if was != now || chosen.used(&["mirror fits"]) {
                        *scaling = *now;
                    }
                    if was_sound != now_sound || chosen.used(&["mirror sound"]) {
                        *sound = *now_sound;
                    }
                }
                (
                    ObjectKind::Ndi { scaling: was_fit, quality: was_quality, sound: was_sound, .. },
                    ObjectKind::Ndi { scaling: now_fit, quality: now_quality, sound: now_sound, .. },
                    ObjectKind::Ndi { scaling, quality, sound, .. },
                ) => {
                    if was_fit != now_fit || chosen.used(&["ndi fits"]) {
                        *scaling = *now_fit;
                    }
                    if was_quality != now_quality || chosen.used(&["ndi quality"]) {
                        *quality = *now_quality;
                    }
                    if was_sound != now_sound || chosen.used(&["ndi sound"]) {
                        *sound = *now_sound;
                    }
                }
                _ => {}
            }
            if before.flip_h != after.flip_h {
                object.flip_h = after.flip_h;
            }
            if before.flip_v != after.flip_v {
                object.flip_v = after.flip_v;
            }
            if moved_by != (0.0, 0.0, 0.0, 0.0)
                && let Some(frame) = frame
            {
                object.frame = Some(SlideRect {
                    x: frame.x + moved_by.0,
                    y: frame.y + moved_by.1,
                    // (A line is thinner, and stays so while it is moved.)
                    w: (frame.w + moved_by.2).max(MIN_SIDE.min(frame.w)),
                    h: (frame.h + moved_by.3).max(MIN_SIDE.min(frame.h)),
                });
            }
            if let (Some(look_before), Some(look_after)) = (&look_before, &look_after)
                && (look_before != look_after || chosen.look.is_some())
            {
                let role = object.role.clone();
                if let ObjectKind::Text { style, paragraphs, .. } = &mut object.kind
                    && let Some(base) =
                        template.and_then(|template| template.text_style(role.as_ref(), &TextStyle::default()))
                {
                    let had = style.over(&base);
                    let mut look = had.clone();
                    look.follow_change(look_before, look_after);
                    chosen.give_look(&mut look);
                    let whole = WholeBox::changed(look_before, look_after).or(chosen.whole_box());
                    sp_model::paragraphs::follow_box(paragraphs, whole, look.list);
                    if look != had {
                        *style = TextStyle::between(&base, &look);
                    }
                }
            }
        }
    }

    /// Moves every selected object by an amount, as the arrow keys do.
    pub fn nudge(&mut self, theme: &Theme, by: (f32, f32)) {
        for id in self.selection() {
            let frame = self.slide.objects.iter().find(|o| o.id == id).map(|o| object_frame(&self.slide, o, theme));
            if let (Some(frame), Some(object)) = (frame, self.slide.objects.iter_mut().find(|o| o.id == id)) {
                object.frame = Some(moved(frame, by));
            }
        }
    }

    /// Moves an object to a place in the Objects list, which runs from the front of the slide to
    /// the back: `slot` is how many rows of the list will be above it (on a theme's layout, the
    /// nearest place it may go: see [`stack_slot`](Self::stack_slot)). One undo step. Returns
    /// true if it moved.
    pub fn move_in_stack(&mut self, id: Uuid, slot: usize) -> bool {
        let slot = self.stack_slot(id, slot);
        let mut list: Vec<Object> = self.slide.objects.iter().rev().cloned().collect();
        let Some(from) = list.iter().position(|object| object.id == id) else { return false };
        let to = if slot > from { slot - 1 } else { slot }.min(list.len() - 1);
        if to == from {
            return false;
        }
        self.record();
        let object = list.remove(from);
        list.insert(to, object);
        list.reverse();
        self.slide.objects = list;
        true
    }

    /// Where in the Objects list an object taken to `slot` (how many rows will be above it)
    /// goes. Anywhere, but on a theme's layout (`layered`): a text box among the text boxes, and
    /// a shape, picture or video above them all (in front of the words) or below them all, at
    /// whichever is nearer.
    pub fn stack_slot(&self, id: Uuid, slot: usize) -> usize {
        let list: Vec<&Object> = self.slide.objects.iter().rev().collect();
        if !self.layered {
            return slot;
        }
        let (Some(first), Some(last)) =
            (list.iter().position(|o| is_words_box(o)), list.iter().rposition(|o| is_words_box(o)))
        else {
            return slot;
        };
        match list.iter().find(|object| object.id == id) {
            Some(object) if is_words_box(object) => slot.clamp(first, last + 1),
            Some(_) if slot > first && slot <= last => {
                if slot - first <= last + 1 - slot {
                    first
                } else {
                    last + 1
                }
            }
            _ => slot,
        }
    }

    /// On a theme's layout, puts the objects in the order its template keeps them (see
    /// `layered`): the shapes, pictures and videos behind the words, the text boxes, then those
    /// in front of the words, which are those with a text box behind them. One `is_new` says the
    /// layout hasn't had yet (just added or pasted) starts behind the words, as before.
    pub fn keep_layers(&mut self, is_new: impl Fn(Uuid) -> bool) {
        let first_text = self.slide.objects.iter().position(is_words_box);
        let (mut behind, mut texts, mut front) = (Vec::new(), Vec::new(), Vec::new());
        for (at, object) in std::mem::take(&mut self.slide.objects).into_iter().enumerate() {
            if is_words_box(&object) {
                texts.push(object);
            } else if first_text.is_some_and(|first| at > first) && !is_new(object.id) {
                front.push(object);
            } else {
                behind.push(object);
            }
        }
        self.slide.objects = behind.into_iter().chain(texts).chain(front).collect();
    }

    /// Changes the look of every selected text object the same way. Each keeps only what differs
    /// from its theme box, so it still follows the theme in everything else. Returns true if
    /// anything changed.
    pub fn restyle(&mut self, theme: &Theme, change: impl Fn(&mut sp_model::BoxStyle)) -> bool {
        let ids = self.selection();
        let Some(template) = theme.template_for(&self.slide).cloned() else { return false };
        let selected_words = self.selected_words();
        let mut changed = false;
        for object in self.slide.objects.iter_mut().filter(|object| ids.contains(&object.id)) {
            // The look it has with no settings of its own: its box's, or for words with no
            // box to wait for (a template's fixed text) the plain look they are drawn with.
            let Some(base) = template.text_style(object.role.as_ref(), &TextStyle::default()) else { continue };
            let ObjectKind::Text { text, style, spans, paragraphs } = &mut object.kind else { continue };
            let before_spans = spans.clone();
            let box_look = style.over(&base);
            let mut look = box_look.clone();
            change(&mut look);
            let length = text.chars().count();
            match selected_words.filter(|(id, ..)| *id == object.id) {
                // Words are selected: the settings a word can have go to those words, the rest
                // (alignment, shadow) to the box.
                Some((_, from, to)) => {
                    sp_model::restyle_range(spans, from, to, length, &box_look, &change);
                    let keep = |look: &mut sp_model::BoxStyle| {
                        look.font_family.clone_from(&box_look.font_family);
                        (look.size, look.weight, look.italic) = (box_look.size, box_look.weight, box_look.italic);
                        (look.underline, look.strike, look.fill) = (box_look.underline, box_look.strike, box_look.fill);
                    };
                    keep(&mut look);
                }
                // A whole box: what it changes in the box's look is no longer set word by word.
                None => {
                    clear_spans_for_changes(spans, length, &box_look, &look);
                    let (shown, _) = sp_model::look_of_range(spans, 0, length, &box_look);
                    let mut target = shown.clone();
                    change(&mut target);
                    apply_to_whole_box(spans, length, &shown, &target, &mut look);
                }
            }
            let own = TextStyle::between(&base, &look);
            let before_lines = paragraphs.clone();
            let set = WholeBox::set_by(&box_look, &change);
            // (A colour for the words selected is theirs.)
            let of_words = selected_words.is_some_and(|(id, ..)| id == object.id);
            let set = WholeBox { color: set.color && !of_words, ..set };
            sp_model::paragraphs::follow_box(paragraphs, set, look.list);
            if own != *style || *spans != before_spans || *paragraphs != before_lines {
                *style = own;
                changed = true;
            }
        }
        if changed {
            // One step of its own: not folded into the typing just before it.
            self.last_recorded = f64::NEG_INFINITY;
        }
        changed
    }

    /// Bent words are drawn straight while they are typed in, where the caret is, and bend again after.
    pub fn straighten_words_typed_in(&self, slide: &mut Slide) {
        if let Some(object) = slide.objects.iter_mut().find(|object| Some(object.id) == self.typing) {
            object.words_along = None;
        }
    }

    /// The text object being typed in, and the first and last character of the words selected
    /// in it, if any are.
    pub fn selected_words(&self) -> Option<(Uuid, usize, usize)> {
        let (from, to) = self.typing_range.filter(|(from, to)| from < to)?;
        let id = self.typing?;
        self.slide.objects.iter().any(|o| o.id == id && o.as_text().is_some()).then_some((id, from, to))
    }

    /// The look the controls show for the selected text object: the look of the selected words
    /// if any are selected (and which settings differ among them), else the box's.
    pub fn look_shown(&self, theme: &Theme) -> Option<(sp_model::BoxStyle, sp_model::SpanMix)> {
        let object = self.selected_object()?;
        let box_look = theme.text_style_on(&self.slide, object.role.as_ref(), object.text_style()?)?;
        Some(match self.selected_words().filter(|(id, ..)| *id == object.id) {
            Some((_, from, to)) => sp_model::look_of_range(object.spans(), from, to, &box_look),
            None => {
                sp_model::look_of_range(object.spans(), 0, object.as_text().map_or(0, |t| t.chars().count()), &box_look)
            }
        })
    }

    /// Starts a new undo step with the next change, whatever came just before it.
    pub fn break_run(&mut self) {
        self.last_recorded = f64::NEG_INFINITY;
    }

    /// Changes the words of every selected text object. Returns true if any changed.
    pub fn retext(&mut self, change: impl Fn(&str) -> String) -> bool {
        let ids = self.selection();
        let mut changed = false;
        for object in self.slide.objects.iter_mut().filter(|object| ids.contains(&object.id)) {
            let ObjectKind::Text { text, .. } = &object.kind else { continue };
            let new = change(text);
            if new != *text {
                // Words that stay, stay styled: only the part that changed is replaced.
                object.set_text(&new);
                changed = true;
            }
        }
        changed
    }

    /// Moves the selected object to the front of the slide, or to the back.
    pub fn move_to_end_of_stack(&mut self, front: bool) -> bool {
        let Some(id) = self.selected else { return false };
        let slot = if front { 0 } else { self.slide.objects.len() };
        self.move_in_stack(id, slot)
    }

    /// Lines the selected objects up with the slide's sides or middle: 0 left, 1 centre, 2
    /// right across; 3 top, 4 middle, 5 bottom down. Locked objects stay put.
    pub fn align_to_slide(&mut self, theme: &Theme, edge: u8) -> bool {
        let ids = self.selection();
        if ids.is_empty() {
            return false;
        }
        self.record();
        let slide = self.slide.clone();
        let mut changed = false;
        for object in self.slide.objects.iter_mut().filter(|o| ids.contains(&o.id) && !o.locked) {
            let mut frame = object_frame(&slide, object, theme);
            match edge {
                0 => frame.x = 0.0,
                1 => frame.x = (SLIDE_WIDTH - frame.w) / 2.0,
                2 => frame.x = SLIDE_WIDTH - frame.w,
                3 => frame.y = 0.0,
                4 => frame.y = (SLIDE_HEIGHT - frame.h) / 2.0,
                _ => frame.y = SLIDE_HEIGHT - frame.h,
            }
            changed |= object.frame != Some(frame);
            object.frame = Some(frame);
        }
        changed
    }

    /// Mirrors the selected objects left to right, or top to bottom.
    pub fn flip(&mut self, across: bool) -> bool {
        let ids = self.selection();
        if ids.is_empty() {
            return false;
        }
        self.record();
        for object in self.slide.objects.iter_mut().filter(|o| ids.contains(&o.id) && !o.locked) {
            if across {
                object.flip_h = !object.flip_h;
            } else {
                object.flip_v = !object.flip_v;
            }
        }
        true
    }

    /// Locks the selected objects, or unlocks every object on the slide.
    pub fn lock(&mut self, lock: bool) -> bool {
        let ids = self.selection();
        let mut changed = false;
        for object in &mut self.slide.objects {
            let wanted = if lock { object.locked || ids.contains(&object.id) } else { false };
            changed |= object.locked != wanted;
            object.locked = wanted;
        }
        if lock {
            self.select_only(None);
        }
        changed
    }

    /// Spreads the selected objects out evenly, leaving the first and last where they are:
    /// across (equal gaps between them, left to right) or down. Needs three or more objects.
    pub fn distribute(&mut self, theme: &Theme, across: bool) -> bool {
        let ids = self.selection();
        let mut placed: Vec<(Uuid, SlideRect)> = self
            .slide
            .objects
            .iter()
            .filter(|object| ids.contains(&object.id))
            .map(|object| (object.id, object_frame(&self.slide, object, theme)))
            .collect();
        if placed.len() < 3 {
            return false;
        }
        let start = |rect: &SlideRect| if across { rect.x } else { rect.y };
        let length = |rect: &SlideRect| if across { rect.w } else { rect.h };
        placed.sort_by(|a, b| start(&a.1).total_cmp(&start(&b.1)));
        let first = placed[0].1;
        let last = placed[placed.len() - 1].1;
        let span = start(&last) + length(&last) - start(&first);
        let filled: f32 = placed.iter().map(|(_, rect)| length(rect)).sum();
        let gap = (span - filled) / (placed.len() - 1) as f32;
        let mut at = start(&first);
        let mut changed = false;
        for (id, rect) in placed {
            let mut moved = rect;
            if across {
                moved.x = at;
            } else {
                moved.y = at;
            }
            at += length(&rect) + gap;
            if let Some(object) = self.slide.objects.iter_mut().find(|object| object.id == id)
                && moved != rect
            {
                object.frame = Some(moved);
                changed = true;
            }
        }
        changed
    }

    /// Moves the selected object one place up (`true`) or down the stack. On a theme's layout
    /// (`layered`) a shape, picture or video next to the text boxes goes past them all, and a
    /// text box goes no further than they do. Returns true if it moved.
    pub fn restack(&mut self, forward: bool) -> bool {
        let Some(id) = self.selected else { return false };
        let objects = &self.slide.objects;
        let Some(index) = objects.iter().position(|o| o.id == id) else { return false };
        let target = if forward { index + 1 } else { index.wrapping_sub(1) };
        if target >= objects.len() {
            return false;
        }
        if self.layered && is_words_box(&objects[index]) != is_words_box(&objects[target]) {
            if is_words_box(&objects[index]) {
                return false;
            }
            // The far side of the text boxes: after the last of them, or before the first.
            let to =
                if forward { objects.iter().rposition(is_words_box) } else { objects.iter().position(is_words_box) };
            let Some(to) = to else { return false };
            self.record();
            let object = self.slide.objects.remove(index);
            self.slide.objects.insert(to, object);
            return true;
        }
        self.record();
        self.slide.objects.swap(index, target);
        true
    }

    /// Gives the selected object back to the theme: its own place, turn and fade are dropped.
    pub fn reset_to_theme(&mut self) -> bool {
        let Some(object) = self.selected_object() else { return false };
        if object.frame.is_none() && object.rotation == 0.0 && object.opacity == 1.0 {
            return false;
        }
        self.record();
        if let Some(object) = self.selected_object_mut() {
            object.frame = None;
            object.rotation = 0.0;
            object.opacity = 1.0;
        }
        true
    }

    /// A press on the slide at a point. It grabs a handle of the selected object, or selects
    /// the object under the point and gets ready to move the selection. With `extend` (Shift
    /// or Command held) it adds the object to the selection, or takes it out, and moves nothing.
    pub fn press(&mut self, theme: &Theme, point: (f32, f32), handle_reach: f32, extend: bool) {
        self.drag = None;
        self.drag_others.clear();
        // The selected object's handles come first: half of each lies outside the object, and
        // a press there resizes it rather than starting a rectangle or picking what is behind.
        if !extend
            && self.also.is_empty()
            && let Some(object) = self.selected_object()
            && object.rotation == 0.0
        {
            let from = object_frame(&self.slide, object, theme);
            if let Some(handle) = handle_at(from, point, handle_reach) {
                self.drag = Some(Drag::Resize { id: object.id, handle, from, start: point });
                return;
            }
        }
        let hit = object_at(&self.slide, theme, point, handle_reach / 2.0);
        // A press on empty slide starts dragging out a rectangle. With Shift or Command held
        // what is already selected is kept, and the rectangle adds to it.
        if hit.is_none() {
            self.marquee_kept = if extend { self.selection() } else { Vec::new() };
            if !extend {
                self.select_only(None);
            }
            self.marquee_frames = self
                .slide
                .objects
                .iter()
                .filter(|o| !o.hidden && !o.locked)
                .map(|o| (o.id, object_frame(&self.slide, o, theme)))
                .collect();
            self.drag = Some(Drag::Select { start: point });
            return;
        }
        if extend {
            if let Some(id) = hit {
                self.toggle_selected(id);
            }
            return;
        }
        // A press on something already selected keeps the whole selection, so it can be
        // dragged together; a press anywhere else selects just what is there.
        match hit {
            Some(id) if self.is_selected(id) => {}
            other => self.select_only(other),
        }
        let frame_of = |draft: &EditDraft, id: Uuid| {
            draft.slide.objects.iter().find(|o| o.id == id).map(|o| object_frame(&draft.slide, o, theme))
        };
        // The object under the pointer leads the drag; the rest follow it.
        if let Some(lead) = hit.or(self.selected)
            && let Some(from) = frame_of(self, lead)
        {
            self.drag = Some(Drag::Move { id: lead, from, start: point });
            let followers: Vec<Uuid> = self.selection().into_iter().filter(|id| *id != lead).collect();
            self.drag_others = followers.into_iter().filter_map(|id| Some((id, frame_of(self, id)?))).collect();
        }
    }

    /// Moves the drag to a point. `keep_shape` (Shift held) keeps a box's proportions while a
    /// corner is dragged. `snap` pulls a moved object onto nearby lines: the slide's edges
    /// and middle, and the other objects'.
    pub fn drag_to(&mut self, point: (f32, f32), keep_shape: bool, snap: bool) -> bool {
        let Some(drag) = self.drag else { return false };
        self.guides.clear();
        if let Drag::Select { start } = drag {
            // Everything the rectangle touches is selected, along with what was kept.
            let (left, right) = (start.0.min(point.0), start.0.max(point.0));
            let (top, bottom) = (start.1.min(point.1), start.1.max(point.1));
            let touched = self
                .marquee_frames
                .iter()
                .filter(|(_, f)| f.x < right && f.x + f.w > left && f.y < bottom && f.y + f.h > top)
                .map(|(id, _)| *id);
            let mut ids = self.marquee_kept.clone();
            for id in touched {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            self.selected = ids.first().copied();
            self.also = ids.into_iter().skip(1).collect();
            self.marquee = Some((start, point));
            return false;
        }
        let (id, frame) = match drag {
            Drag::Move { id, from, start } => {
                let free = moved(from, (point.0 - start.0, point.1 - start.1));
                if snap {
                    // Everything that is not being moved is something to line up with.
                    let moving: Vec<Uuid> = self.drag_others.iter().map(|(id, _)| *id).chain([id]).collect();
                    let still: Vec<SlideRect> = self
                        .slide
                        .objects
                        .iter()
                        .filter(|o| !moving.contains(&o.id) && !o.hidden)
                        .filter_map(|o| o.frame)
                        .collect();
                    let (frame, guides) = snapped_on(free, &still, self.grid);
                    self.guides = guides;
                    (id, frame)
                } else {
                    (id, free)
                }
            }
            Drag::Select { .. } => return false,
            Drag::Resize { id, handle, from, start } => {
                let free = resized(from, handle, (point.0 - start.0, point.1 - start.1));
                if keep_shape {
                    // Keeping the box's shape decides both edges; lines are not followed.
                    (id, same_shape(from, handle, free))
                } else if snap {
                    let still: Vec<SlideRect> =
                        self.slide.objects.iter().filter(|o| o.id != id && !o.hidden).filter_map(|o| o.frame).collect();
                    let (frame, guides) = snapped_resize_on(free, handle, &still, self.grid);
                    self.guides = guides;
                    (id, frame)
                } else {
                    (id, free)
                }
            }
        };
        let Some(index) = self.slide.objects.iter().position(|o| o.id == id) else { return false };
        if self.slide.objects[index].frame == Some(frame) {
            return false;
        }
        // The first movement of a drag is the moment to remember where things were.
        let before = self.slide.clone();
        self.slide.objects[index].frame = Some(frame);
        let (Drag::Move { from, .. } | Drag::Resize { from, .. }) = drag else { return false };
        // The rest of the selection moves by exactly as much as the object being dragged.
        if matches!(drag, Drag::Move { .. }) {
            let by = (frame.x - from.x, frame.y - from.y);
            for (other, was) in self.drag_others.clone() {
                if let Some(object) = self.slide.objects.iter_mut().find(|o| o.id == other) {
                    object.frame = Some(moved(was, by));
                }
            }
        }
        if before.objects[index].frame.is_none() || before.objects[index].frame == Some(from) {
            self.record_slide(before);
        }
        true
    }

    pub fn release(&mut self) {
        self.drag = None;
        self.drag_others.clear();
        self.guides.clear();
        self.marquee = None;
        self.marquee_frames.clear();
        self.marquee_kept.clear();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use sp_model::parse_song_text;

    #[test]
    fn a_boxs_role_is_shown_in_the_language_set_and_its_name_is_never_saved_translated() {
        use crate::i18n::{Language, with_language};
        use sp_model::{Object, Role};
        let roles = [Role::primary(), Role::translation(), Role::reference(), Role::translation_reference()];
        // In English the window's words are sp-model's labels, which the files keep.
        for role in &roles {
            assert_eq!(with_language(Language::English, || super::role_label(role)), role.label());
        }
        let spanish: Vec<String> = with_language(Language::Spanish, || roles.iter().map(super::role_label).collect());
        assert_eq!(spanish, ["Principal", "Traducción", "Referencia", "Referencia de la traducción"]);
        // A role of a theme's own is called by its name.
        assert_eq!(
            with_language(Language::Spanish, || super::role_label(&Role("verse-text".to_owned()))),
            "Verse text"
        );
        // A box named after its role is shown as its role is called; typed back so, it keeps
        // the English label (no name of its own); a name of its own stays as typed.
        let mut object = Object::text(Role::primary(), "Text");
        object.name = Role::primary().label();
        with_language(Language::Spanish, || {
            assert_eq!(super::object_name(&object), "Principal");
            assert_eq!(super::typed_object_name(&object, "Principal"), "Main");
            assert_eq!(super::typed_object_name(&object, "Coro"), "Coro");
        });
    }

    /// A template of the built-in theme without the boxes of `gone`, open in the Theme Editor.
    fn template_without(at: usize, gone: &[sp_model::Role]) -> (sp_model::ThemeTemplate, EditDraft) {
        let mut template = sp_model::Theme::builtin().templates[at].clone();
        template.boxes.retain(|style| !gone.contains(&style.role));
        let draft = EditDraft::of_template(&template, at);
        (template, draft)
    }

    /// One change in the Theme Editor, settled as the window settles it; returns what each box
    /// the change added holds (`None`: fixed text).
    fn settled(
        template: &sp_model::ThemeTemplate,
        draft: &mut EditDraft,
        change: impl FnOnce(&mut EditDraft),
    ) -> Vec<Option<String>> {
        let before = draft.slide.clone();
        change(draft);
        super::settle_boxes(template, &before, &mut draft.slide);
        let new = |object: &&Object| !before.objects.iter().any(|had| had.id == object.id);
        draft.slide.objects.iter().filter(new).map(|object| object.role.clone().map(|role| role.0)).collect()
    }

    fn held(role: &str) -> Option<String> {
        Some(role.to_owned())
    }

    #[test]
    fn a_new_box_holds_main_then_fixed_text() {
        use sp_model::Role;
        // Neither Main nor Translation: the template has its Reference box alone.
        let (template, mut draft) = template_without(0, &[Role::primary(), Role::translation()]);
        assert_eq!(settled(&template, &mut draft, EditDraft::add_text), [held("primary")]);
        assert_eq!(settled(&template, &mut draft, EditDraft::add_text), [None]);
        assert_eq!(settled(&template, &mut draft, EditDraft::add_text), [None]);
        // Translation is still available when requested explicitly.
        assert_eq!(
            settled(&template, &mut draft, |draft| {
                crate::add_bar::add_words_box(draft, Role::translation(), "Translation".to_owned());
            }),
            [held("translation")]
        );
        // The fixed text carries a whole look of its own; the boxes for words stay as added.
        let fixed: Vec<&Object> = draft.slide.objects.iter().filter(|o| is_text(o) && o.role.is_none()).collect();
        assert_eq!(fixed.len(), 2);
        assert!(fixed.iter().all(|object| object.text_style().is_some_and(|style| style.size.is_some())));
        // A change later (a box moved) gives no fixed text a role, though one came free.
        let main = draft.slide.objects.iter().position(|o| o.role == Some(Role::primary())).expect("the Main box");
        assert!(settled(&template, &mut draft, |draft| drop(draft.slide.objects.remove(main))).is_empty());
        let roles: Vec<Option<Role>> = draft.slide.objects.iter().map(|object| object.role.clone()).collect();
        assert_eq!(roles, [Some(Role::reference()), None, None, Some(Role::translation())]);
        // The template made of it has a box for each role and the fixed text among its objects.
        let saved = template.with_slide(&draft.slide);
        assert_eq!(
            saved.boxes.iter().map(|style| style.role.0.as_str()).collect::<Vec<_>>(),
            ["reference", "translation"]
        );
        assert_eq!(saved.objects.len(), 2);
        // On a template Bible slides are drawn with: Main, then Reference.
        let bible = sp_model::Theme::builtin().bible_template_index();
        let (template, mut draft) = template_without(
            bible,
            &sp_model::Theme::builtin().templates[bible].boxes.iter().map(|b| b.role.clone()).collect::<Vec<_>>(),
        );
        assert_eq!(settled(&template, &mut draft, EditDraft::add_text), [held("primary")]);
        assert_eq!(settled(&template, &mut draft, EditDraft::add_text), [held("reference")]);
        assert_eq!(settled(&template, &mut draft, EditDraft::add_text), [None]);
    }

    #[test]
    fn a_box_named_main_never_gets_a_role_made_from_its_name() {
        use sp_model::Role;
        // The church's steps: with the Main box there, a copy of it is pasted, named "Main".
        let (template, mut draft) = template_without(0, &[]);
        let named_main = |draft: &mut EditDraft| {
            draft.add_text();
            draft.selected_object_mut().expect("the new box").name = "Main".to_owned();
        };
        assert_eq!(settled(&template, &mut draft, named_main), [None], "Main and Translation are taken");
        let saved = template.with_slide(&draft.slide);
        assert_eq!(saved.boxes, template.boxes, "no box was made of it");
        assert!(saved.style_for(&Role("main".to_owned())).is_none());
        // With no Main box, a new box holds the main words, whatever it is called.
        let (template, mut draft) = template_without(0, &[Role::primary()]);
        let named = |name: &'static str| {
            move |draft: &mut EditDraft| {
                draft.add_text();
                draft.selected_object_mut().expect("the new box").name = name.to_owned();
            }
        };
        assert_eq!(settled(&template, &mut draft, named("Lyrics")), [held("primary")]);
        assert_eq!(settled(&template, &mut draft, named("Main")), [None]);
    }

    #[test]
    fn a_pasted_box_keeps_a_free_role_and_never_takes_a_taken_one() {
        use sp_model::Role;
        let theme = sp_model::Theme::builtin();
        // Copied from Two languages: its Main and Translation boxes.
        let (_, two) = template_without(0, &[]);
        let copied: Vec<Object> = two.slide.objects.iter().filter(|o| is_words_box(o)).take(2).cloned().collect();
        assert_eq!(copied.iter().map(|o| o.role.clone().unwrap().0).collect::<Vec<_>>(), ["primary", "translation"]);
        // Pasted into One language (Main and Reference): Main is taken there, Translation free.
        // The copy of Translation keeps its role; the copy of Main is fixed text.
        let (template, mut draft) = template_without(1, &[]);
        assert_eq!(settled(&template, &mut draft, |draft| draft.paste(&copied)), [None, held("translation")]);
        assert!(draft.slide.objects.iter().any(|o| o.role.is_none() && o.name == copied[0].name));
        // Pasted alone, the copy of Main is still fixed text.
        let (template, mut draft) = template_without(1, &[]);
        assert_eq!(settled(&template, &mut draft, |draft| draft.paste(&copied[..1])), [None]);
        // Into a template without its Main box, the copy of Main is the Main box.
        let (template, mut draft) = template_without(1, &[Role::primary()]);
        assert_eq!(settled(&template, &mut draft, |draft| draft.paste(&copied[..1])), [held("primary")]);
        // Duplicated where it is (Command-D): Main and Translation are taken, so fixed text.
        let (template, mut draft) = template_without(0, &[]);
        draft.selected = draft.slide.objects.first().map(|object| object.id);
        assert_eq!(settled(&template, &mut draft, |draft| draft.paste(&draft.copied(&theme))), [None]);
        // A box with a kind of the template's own, pasted where that kind is free, keeps it:
        // the Bible page's boxes for each translation are copied between templates as before.
        let mut verse = copied[0].clone();
        verse.role = Some(Role("ru-verse".to_owned()));
        let (template, mut draft) = template_without(0, &[]);
        assert_eq!(settled(&template, &mut draft, |draft| draft.paste(&[verse.clone()])), [held("ru-verse")]);
        assert_eq!(settled(&template, &mut draft, |draft| draft.paste(&[verse])), [None], "taken now");
        // On a song's slide a copy still belongs to no box.
        let mut slide = EditDraft::of_slide(two.slide.clone(), 0);
        slide.paste(&copied);
        assert!(slide.slide.objects.iter().rev().take(2).all(|object| object.role.is_none()));
    }

    #[test]
    fn adding_text_keeps_a_one_language_song_on_its_template() {
        let mut theme = sp_model::Theme::builtin();
        let (template, mut draft) = template_without(1, &[]);
        let song = sp_model::parse_song_text("River", "One language");
        let slide = &song.groups[0].slides[0];
        assert_eq!(theme.template_for(slide).unwrap().id, template.id);
        let roles = settled(&template, &mut draft, EditDraft::add_text);
        theme.templates[1] = template.with_slide(&draft.slide);
        assert_eq!(theme.template_for(slide).unwrap().id, template.id);
        assert_eq!(roles, [None]);
    }

    #[test]
    fn fixed_text_samples_are_only_shown_on_the_theme_canvas() {
        let (template, mut draft) = template_without(0, &[]);
        assert_eq!(settled(&template, &mut draft, EditDraft::add_text), [None]);
        let saved = template.with_slide(&draft.slide);
        assert_eq!(saved.objects[0].as_text(), Some(""));
        let mut canvas = draft.slide.clone();
        super::theme_canvas_samples(&mut canvas);
        assert_eq!(canvas.objects.last().unwrap().as_text(), Some(super::sample_words()));

        let before = draft.slide.clone();
        draft.slide.objects[0].role = None;
        super::settle_boxes(&template, &before, &mut draft.slide);
        let saved = template.with_slide(&draft.slide);
        let converted = saved.objects.iter().find(|object| object.id == before.objects[0].id).unwrap();
        assert_eq!(converted.as_text(), Some(""));
        let fixed = draft.slide.objects.last_mut().unwrap();
        fixed.set_text("Welcome");
        super::settle_boxes(&template, &before, &mut draft.slide);
        assert!(template.with_slide(&draft.slide).objects.iter().any(|object| object.as_text() == Some("Welcome")));
    }

    #[test]
    fn the_bible_pages_boxes_for_each_translation_keep_their_roles() {
        use sp_model::Role;
        // A Bible template whose boxes all have roles of their own, as the Bible page names
        // the box each translation's verse and reference go in.
        let theme = sp_model::Theme::builtin();
        let mut template = theme.templates[theme.bible_template_index()].clone();
        let own = ["ru-verse", "ru-ref", "en-verse", "en-ref"];
        for (style, role) in template.boxes.iter_mut().zip(own) {
            style.role = Role(role.to_owned());
        }
        let roles = |template: &sp_model::ThemeTemplate| {
            template.boxes.iter().map(|style| style.role.0.clone()).collect::<Vec<_>>()
        };
        // Opened in the Theme Editor and changed (a box moved): every box holds what it held.
        let mut draft = EditDraft::of_template(&template, 0);
        let moved = |draft: &mut EditDraft| {
            draft.slide.objects[0].frame = Some(SlideRect { x: 8.0, y: 8.0, w: 400.0, h: 90.0 })
        };
        assert!(settled(&template, &mut draft, moved).is_empty());
        assert_eq!(roles(&template.with_slide(&draft.slide)), own);
        assert!(template.with_slide(&draft.slide).objects.is_empty(), "none became fixed text");
        // A box added for a third translation (Add a Box, the Add toolbar) keeps the role given.
        let third = |draft: &mut EditDraft| {
            crate::add_bar::add_words_box(draft, Role("es-verse".to_owned()), "Spanish verse".to_owned());
        };
        assert_eq!(settled(&template, &mut draft, third), [held("es-verse")]);
        assert_eq!(roles(&template.with_slide(&draft.slide)), ["ru-verse", "ru-ref", "en-verse", "en-ref", "es-verse"]);
    }

    #[test]
    fn holds_changes_keep_fixed_text_and_boxes_on_their_sides_of_the_words() {
        use sp_model::Role;
        let (template, mut draft) = template_without(0, &[]);
        let band = Object::shape(sp_model::Shape::Rectangle);
        draft.slide.objects.insert(0, band.clone());
        assert_eq!(settled(&template, &mut draft, EditDraft::add_text), [None]);
        let fixed = draft.selected.expect("the new box is picked");
        // Holds › Main, the Main box having gone: the fixed text is a box for words, among them.
        draft.slide.objects.retain(|object| object.role != Some(Role::primary()));
        let before = draft.slide.clone();
        draft.selected_object_mut().unwrap().role = Some(Role::primary());
        super::settle_boxes(&template, &before, &mut draft.slide);
        let saved = template.with_slide(&draft.slide);
        assert!(saved.style_for(&Role::primary()).is_some());
        assert_eq!((saved.objects.len(), saved.in_front.len()), (1, 0), "the band stays behind the words");
        // Holds › Fixed text: it has no role again and keeps the look it had as the Main box.
        let look = saved.style_for(&Role::primary()).unwrap().clone();
        let before = draft.slide.clone();
        draft.slide.objects.iter_mut().find(|object| object.id == fixed).unwrap().role = None;
        super::settle_boxes(&saved, &before, &mut draft.slide);
        let object = draft.slide.objects.iter().find(|object| object.id == fixed).unwrap();
        assert_eq!(object.text_style(), Some(&sp_model::TextStyle::all(&look)));
        assert!(template.with_slide(&draft.slide).style_for(&Role::primary()).is_none());
    }

    #[test]
    fn a_role_of_a_templates_own_never_looks_like_a_built_in_box() {
        use crate::i18n::{Language, with_language};
        use sp_model::Role;
        let own = |name: &str| Role(name.to_owned());
        with_language(Language::English, || {
            assert_eq!(super::role_label(&Role::primary()), "Main");
            assert_eq!(super::role_label(&own("main")), "Main (own box)");
            // Named as one of them in another of the app's languages, too.
            assert_eq!(super::role_label(&own("traducción")), "Traducción (own box)");
            // Any other role of its own is called by its name, as before.
            assert_eq!(super::role_label(&own("main-2")), "Main 2");
            assert_eq!(super::role_label(&own("verse-text")), "Verse text");
        });
        with_language(Language::Spanish, || {
            assert_eq!(super::role_label(&own("principal")), "Principal (cuadro propio)");
        });
        for language in Language::ALL {
            let (main, own_main) =
                with_language(language, || (super::role_label(&Role::primary()), super::role_label(&own("main"))));
            assert_ne!(main, own_main, "{language:?}");
        }
        // In the Objects list, a template's box named "Main" of its own is not called as the
        // Main box is.
        let mut template = sp_model::Theme::builtin().templates[1].clone();
        let mut own_main = template.style_for(&Role::primary()).unwrap().clone();
        own_main.role = own("main");
        template.boxes.push(own_main);
        let names: Vec<String> = with_language(Language::English, || {
            template.as_slide("Text").objects.iter().map(super::object_name).collect()
        });
        assert_eq!(names, ["Main", "Reference", "Main (own box)"]);
    }

    #[test]
    fn new_boxes_are_named_and_say_their_sample_words_in_the_language_set_and_keep_them() {
        use crate::i18n::{Language, with_language};
        let mut d = draft();
        let before = d.slide.objects.len();
        with_language(Language::Spanish, || {
            d.add_text();
            d.add_shape(sp_model::Shape::Star);
            d.add_shape(sp_model::Shape::Star);
            d.add_web();
            d.add_ndi();
        });
        let added: Vec<(String, Option<String>)> = d.slide.objects[..2]
            .iter()
            .chain(&d.slide.objects[before + 2..])
            .map(|object| (object.name.clone(), object.as_text().map(str::to_owned)))
            .collect();
        let number = (before + 1).to_string();
        // The web page and the NDI source go under the words; the rest in front.
        let expected = [
            ("Página web".to_owned(), None),
            ("Fuente NDI".to_owned(), None),
            (format!("Texto {number}"), Some("Texto".to_owned())),
            ("Estrella".to_owned(), None),
            ("Estrella 2".to_owned(), None),
        ];
        assert_eq!(added, expected);
        // Kept as given: in English the Spanish box is still the app's, by its name and its words.
        with_language(Language::English, || {
            assert!(super::is_new_text_name(&format!("Texto {number}")) && super::is_new_text_name("Text 12"));
            assert!(super::is_sample_words("Texto") && super::is_sample_words("Text"));
            assert_eq!(super::sample_words(), "Text");
        });
        // A church's names and words are its own, in any language.
        for (name, words) in [("Texto final", "Textos"), ("Text", "Text 2"), ("Texto 2a", "texto"), ("Texto ", "")] {
            assert!(!super::is_new_text_name(name), "{name}");
            assert!(!super::is_sample_words(words), "{words}");
        }
    }

    use super::*;

    const F: SlideRect = SlideRect { x: 100.0, y: 200.0, w: 400.0, h: 300.0 };

    /// Typing in bent words changes neither their lines nor their box: they are straight on the canvas
    /// meanwhile, and only those.
    #[test]
    fn bent_words_are_straight_only_while_they_are_typed_in() {
        let mut d = draft();
        let line = sp_model::OutlinePath {
            steps: vec![sp_model::OutlineStep::Move([0.0, 0.5]), sp_model::OutlineStep::Line([1.0, 0.2])],
            fill: sp_model::PathFill::None,
            line: true,
        };
        let lines = sp_model::Outline::new(vec![line]);
        let mut words = ["One", "Two"].map(|words| Object::text(sp_model::Role::primary(), words));
        words.iter_mut().for_each(|words| words.words_along = lines.clone());
        let ids = words.each_ref().map(|words| words.id);
        d.slide.objects.extend(words);
        let on_canvas = |d: &EditDraft| {
            let mut slide = d.slide.clone();
            d.straighten_words_typed_in(&mut slide);
            ids.map(|id| slide.objects.iter().find(|o| o.id == id).unwrap().clone())
        };
        let before = on_canvas(&d);
        assert!(before.iter().all(|o| o.words_along == lines));
        d.typing = Some(ids[0]);
        d.slide.objects.iter_mut().find(|o| o.id == ids[0]).unwrap().set_text("One and more");
        let during = on_canvas(&d);
        assert!(during[0].words_along.is_none() && during[1] == before[1]);
        d.typing = None;
        let after = on_canvas(&d);
        assert_eq!((&after[0].words_along, after[0].frame), (&lines, before[0].frame));
    }

    fn draft() -> EditDraft {
        let show = Show::new(vec![Arc::new(parse_song_text("S", "Main words\n--\nПеревод\n"))]);
        EditDraft::of(&show, SlideRef { presentation: 0, slide: 0 }).unwrap()
    }

    #[test]
    fn an_ndi_source_box_is_added_as_a_web_page_box_is_named_picked_and_under_the_words() {
        let mut d = draft();
        let before = d.slide.objects.len();
        d.add_ndi();
        let first = d.selected_object().unwrap();
        assert_eq!(first.name, "NDI source");
        assert!(matches!(&first.kind, ObjectKind::Ndi { source, scaling, quality, sound }
            if source.is_empty() && *scaling == sp_model::ImageFit::Fit && *quality == sp_model::NdiQuality::Full && !sound));
        assert_eq!(first.frame, Some(sp_model::WHOLE_SLIDE), "over the whole slide");
        assert_eq!(d.slide.objects.len(), before + 1);
        assert_eq!(d.slide.objects.first().map(|o| o.id), d.selected, "under the words, and the one picked");
        d.add_ndi();
        assert_eq!(d.selected_object().unwrap().name, "NDI source 2");
        // A web page box beside them is counted on its own.
        d.add_web();
        assert_eq!(d.selected_object().unwrap().name, "Web page");
        // One step back takes the last one away.
        d.undo();
        assert_eq!(d.slide.objects.len(), before + 2);
    }

    /// The owner, 26 November: a web page, an AirPlay box or an NDI source is added covering
    /// the whole slide, edge to edge; any other box keeps its own size. It is an ordinary box
    /// after that. (The tools over the slide and a stage layout's Add menu both add through
    /// these.)
    #[test]
    fn a_web_page_an_airplay_and_an_ndi_box_are_added_over_the_whole_slide() {
        let whole = sp_model::WHOLE_SLIDE;
        let mut d = draft();
        let before = d.slide.objects.len();
        d.add_web();
        assert!(matches!(d.selected_object().unwrap().kind, ObjectKind::Web { .. }));
        assert_eq!(d.selected_object().unwrap().frame, Some(whole), "a web page fills the slide");
        d.add_ndi();
        assert!(matches!(d.selected_object().unwrap().kind, ObjectKind::Ndi { .. }));
        assert_eq!(d.selected_object().unwrap().frame, Some(whole), "an NDI source fills the slide");
        d.undo();
        d.add_mirror();
        let airplay = d.selected_object().unwrap();
        assert!(matches!(airplay.kind, ObjectKind::Mirror { .. }));
        assert_eq!(airplay.name, "AirPlay");
        assert_eq!(airplay.frame, Some(whole), "an AirPlay box fills the slide");
        assert!(!airplay.locked && !airplay.hidden);
        d.add_mirror();
        assert_eq!(d.selected_object().unwrap().name, "AirPlay 2");
        assert_eq!(d.slide.objects.len(), before + 3);
        // Made smaller by its corner and moved, as any box is, and Undo puts it back.
        let theme = Theme::builtin();
        d.press(&theme, (SLIDE_WIDTH, SLIDE_HEIGHT), 10.0, false);
        d.drag_to((1440.0, 810.0), false, false);
        d.release();
        assert_eq!(d.selected_object().unwrap().frame, Some(SlideRect { x: 0.0, y: 0.0, w: 1440.0, h: 810.0 }));
        d.nudge(&theme, (10.0, 20.0));
        assert_eq!(d.selected_object().unwrap().frame, Some(SlideRect { x: 10.0, y: 20.0, w: 1440.0, h: 810.0 }));
        d.undo();
        assert_eq!(d.selected_object().unwrap().frame, Some(whole));
        // Undo takes each one away again.
        d.undo();
        d.undo();
        assert_eq!(d.slide.objects.len(), before + 1);
        d.undo();
        assert_eq!(d.slide.objects.len(), before);
        // A text box and a shape keep the sizes they had.
        d.add_text();
        let (w, h) = (SLIDE_WIDTH * 0.75, SLIDE_HEIGHT * 0.75);
        assert_eq!(
            d.selected_object().unwrap().frame,
            Some(SlideRect { x: (SLIDE_WIDTH - w) / 2.0, y: (SLIDE_HEIGHT - h) / 2.0, w, h })
        );
        d.add_shape(sp_model::Shape::Star);
        assert_eq!(d.selected_object().unwrap().frame, Object::shape(sp_model::Shape::Star).frame);
        assert_ne!(d.selected_object().unwrap().frame, Some(whole));
    }

    /// The owner, 27 November ("land behind the words is fine"): a new web page, NDI source or
    /// AirPlay box goes just under the first box of words, over any picture behind them, so the
    /// words stay in front and in reach of a click; with no words on the slide it goes on top.
    /// Text and shapes still go in front.
    #[test]
    fn a_web_page_an_ndi_and_an_airplay_box_go_under_the_words_and_over_a_picture() {
        let ids = |d: &EditDraft| d.slide.objects.iter().map(|o| o.id).collect::<Vec<_>>();
        let adders: [fn(&mut EditDraft); 3] = [EditDraft::add_web, EditDraft::add_ndi, EditDraft::add_mirror];
        for add in adders {
            // A picture behind the words: the new box goes over it and under the first words.
            let mut d = draft();
            let words: Vec<Uuid> = d.slide.objects.iter().filter(|o| is_text(o)).map(|o| o.id).collect();
            assert!(!words.is_empty());
            let picture = Object::image("behind.png".to_owned(), "Behind".to_owned(), 1920, 1080);
            let behind = picture.id;
            d.slide.objects.insert(0, picture);
            let before = ids(&d);
            add(&mut d);
            let new = d.selected.unwrap();
            let after = ids(&d);
            assert_eq!(after.len(), before.len() + 1);
            let at = after.iter().position(|id| *id == new).unwrap();
            assert_eq!(after[at - 1], behind, "over the picture");
            assert_eq!(after[at + 1], words[0], "just under the first words");
            assert_eq!([&after[..at], &after[at + 1..]].concat(), before, "nothing else moves");
            // A click on the words picks the words, not the box behind them; where there are
            // no words it picks the box.
            let theme = Theme::builtin();
            let frame = object_frame(&d.slide, d.slide.objects.iter().find(|o| o.id == words[0]).unwrap(), &theme);
            let on_words = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
            d.select_only(None);
            d.press(&theme, on_words, 8.0, false);
            d.release();
            assert_eq!(d.selected, Some(words[0]), "the words");
            d.select_only(None);
            d.press(&theme, (6.0, 6.0), 8.0, false);
            d.release();
            assert_eq!(d.selected, Some(new), "the box, where there are no words");
            // Picked, it keeps its place: what is drawn over it still is.
            assert_eq!(ids(&d), after, "picking it moves nothing in the layers");
            // With no words on the slide it goes on top; text and shapes still go in front of it.
            let mut d = draft();
            d.slide.objects.retain(|o| !is_text(o));
            d.slide.objects.push(Object::image("behind.png".to_owned(), "Behind".to_owned(), 1920, 1080));
            add(&mut d);
            assert_eq!(d.slide.objects.last().map(|o| o.id), d.selected, "on top with no words");
            d.add_shape(sp_model::Shape::Star);
            assert!(matches!(d.slide.objects.last().unwrap().kind, ObjectKind::Shape { .. }), "a shape in front");
            d.add_text();
            assert!(is_text(d.slide.objects.last().unwrap()), "text in front");
        }
    }

    #[test]
    fn a_shapes_own_outline_is_copied_and_comes_back_with_undo() {
        use sp_model::{Outline, OutlinePath, OutlineStep, PathFill};
        let mut d = draft();
        d.add_shape(sp_model::Shape::Arrow);
        let steps = vec![OutlineStep::Move([0.0, 0.0]), OutlineStep::Line([1.5, 0.5]), OutlineStep::Close];
        let outline = Outline::new(vec![OutlinePath { steps, fill: PathFill::Own, line: true }]);
        assert!(outline.is_some());
        d.selected_object_mut().unwrap().outline = outline.clone();
        let outlined = |d: &EditDraft| d.slide.objects.iter().filter(|o| o.outline == outline).count();
        d.paste(&d.copied(&Theme::builtin()));
        assert_eq!(outlined(&d), 2);
        d.undo();
        assert_eq!(outlined(&d), 1);
        assert!(d.redo());
        assert_eq!(outlined(&d), 2);
        // (Undo took the copy away, and with it what was selected.)
        d.select_only(d.slide.objects.last().map(|o| o.id));
        assert!(d.delete_selected());
        assert_eq!(outlined(&d), 1);
        d.undo();
        assert_eq!(outlined(&d), 2);
    }

    /// The owner's hand-off (27 November, prototype 7816712): a new picture or video goes just
    /// above the slide's background (pictures, videos or a full-slide fill at the bottom of the
    /// layers), under everything else, so a logo added to a slide with a whole-slide background
    /// (an imported PDF or PowerPoint page) is seen, and it never covers the words. With no
    /// background it goes to the bottom; a picture moved up over the words doesn't count, nor a
    /// web page, NDI or AirPlay box. From Media…, a drop on the slide or a stage layout's Add
    /// menu alike.
    #[test]
    fn a_picture_or_a_video_goes_just_above_the_background() {
        let imported = |file: &str, name: &str| crate::images::Imported {
            file: file.to_owned(),
            name: name.to_owned(),
            file_name: crate::images::source_file_name(std::path::Path::new(file)),
            width: 1920,
            height: 1080,
        };
        let ids = |d: &EditDraft| d.slide.objects.iter().map(|o| o.id).collect::<Vec<_>>();
        // A slide with a picture over the whole of it at the bottom, and words.
        let mut d = draft();
        let background = Object::image("page.png".to_owned(), "Page 1".to_owned(), 1920, 1080);
        d.slide.objects.insert(0, background.clone());
        d.add_web();
        let before = ids(&d);
        assert_eq!(before[0], background.id);
        d.add_image(&imported("logo.png", "Logo"));
        let after = ids(&d);
        assert_eq!(after[1], d.selected.unwrap(), "just above the background, and the one picked");
        assert_eq!([&after[..1], &after[2..]].concat(), before, "nothing else moves");
        assert!(is_text(d.slide.objects.last().unwrap()), "the words stay in front");
        d.add_image(&imported("/films/b.mp4", "B"));
        assert_eq!(ids(&d)[2], d.selected.unwrap(), "a video too, above the pictures at the bottom");
        d.undo();
        assert_eq!(ids(&d), after, "Undo takes it away");
        // No picture at the bottom: it goes to the bottom.
        let mut d = draft();
        d.add_text();
        d.add_image(&imported("a.png", "A"));
        assert_eq!(d.slide.objects.first().map(|o| o.id), d.selected, "at the bottom");
        // A picture moved up over a text box stays where it is, and the new one goes under
        // that text box, at the bottom.
        let mut d = draft();
        let above = Object::image("above.png".to_owned(), "Above".to_owned(), 640, 360);
        d.slide.objects.insert(1, above.clone());
        assert!(is_text(&d.slide.objects[0]));
        let before = ids(&d);
        d.add_image(&imported("new.png", "New"));
        let after = ids(&d);
        assert_eq!(after[0], d.selected.unwrap(), "under the first text box");
        assert_eq!(&after[1..], before.as_slice(), "the picture over the words stays where it was");
        // Text and shapes still go in front.
        d.add_shape(sp_model::Shape::Star);
        assert!(matches!(d.slide.objects.last().unwrap().kind, ObjectKind::Shape { .. }));
        // A slide imported from PowerPoint: its Background, a shape over the whole slide, then
        // the words. The new picture goes above the Background and under the words.
        let mut d = draft();
        let mut background = Object::shape(sp_model::Shape::Rectangle);
        background.name = "Background".to_owned();
        background.frame = Some(sp_model::WHOLE_SLIDE);
        background.fill = Some(sp_model::Rgba::WHITE);
        d.slide.objects.insert(0, background.clone());
        let before = ids(&d);
        d.add_image(&imported("logo.png", "Logo"));
        let after = ids(&d);
        assert_eq!(after[0], background.id);
        assert_eq!(after[1], d.selected.unwrap(), "over the PowerPoint Background, under the words");
        assert_eq!([&after[..1], &after[2..]].concat(), before);
        // A web page, NDI or AirPlay box at the bottom isn't background: the new picture goes
        // to the very bottom, under it.
        for add in [EditDraft::add_web as fn(&mut EditDraft), EditDraft::add_ndi, EditDraft::add_mirror] {
            let mut d = draft();
            d.slide.objects.retain(|o| !is_text(o));
            add(&mut d);
            d.add_text();
            d.add_image(&imported("a.png", "A"));
            assert_eq!(d.slide.objects.first().map(|o| o.id), d.selected, "under the box");
        }
    }

    /// Several pictures dropped on the slide at once keep their order: the first dropped is the
    /// lowest, and the last, picked, is on top of them, all under the words.
    #[test]
    fn pictures_dropped_together_keep_their_order() {
        let mut d = draft();
        let words: Vec<Uuid> = d.slide.objects.iter().map(|o| o.id).collect();
        let dropped: Vec<crate::images::Imported> = ["one", "two", "three"]
            .iter()
            .map(|name| crate::images::Imported {
                file: format!("{name}.png"),
                name: (*name).to_owned(),
                file_name: Some(format!("{name}.png")),
                width: 800,
                height: 600,
            })
            .collect();
        dropped.iter().for_each(|picture| d.add_image(picture));
        let names: Vec<&str> = d.slide.objects.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(&names[..3], ["one", "two", "three"]);
        for (object, picture) in d.slide.objects.iter().zip(&dropped) {
            assert!(matches!(&object.kind, ObjectKind::Image { file_name, .. } if *file_name == picture.file_name));
        }
        assert_eq!(d.slide.objects[3..].iter().map(|o| o.id).collect::<Vec<_>>(), words, "under the words");
        assert_eq!(d.selected, Some(d.slide.objects[2].id), "the last one dropped is picked");
        assert!(d.also.is_empty());
    }

    #[test]
    fn handles_sit_on_the_corners_and_the_middles_of_the_sides() {
        assert_eq!(Handle::TopLeft.position(F), (100.0, 200.0));
        assert_eq!(Handle::Right.position(F), (500.0, 350.0));
        assert_eq!(Handle::Bottom.position(F), (300.0, 500.0));
        assert_eq!(handle_at(F, (503.0, 497.0), 6.0), Some(Handle::BottomRight));
        assert_eq!(handle_at(F, (300.0, 350.0), 6.0), None);
    }

    /// A dashed line, or one with an arrowhead, is an outline in a box of no height.
    #[test]
    fn a_line_in_a_box_of_no_height_is_clicked_moved_and_made_longer() {
        use sp_model::{Outline, OutlinePath, OutlineStep, PathFill, StrokeLook};
        let theme = Theme::builtin();
        let flat = |turned: f32| {
            let mut d = draft();
            let mut line = Object::shape(sp_model::Shape::Rectangle);
            let steps = vec![OutlineStep::Move([0.0, 0.0]), OutlineStep::Line([1.0, 0.0])];
            line.outline = Outline::new(vec![OutlinePath { steps, fill: PathFill::None, line: true }]);
            line.fill = None;
            line.stroke = Some(StrokeLook { width: 6.0, color: sp_model::Rgba::WHITE });
            line.frame = Some(SlideRect { x: 400.0, y: 1000.0, w: 400.0, h: 0.0 });
            line.rotation = turned;
            let id = line.id;
            d.slide.objects = vec![line];
            (d, id)
        };
        let (mut d, id) = flat(0.0);
        assert_eq!(object_at(&d.slide, &theme, (600.0, 1002.0), 0.0), Some(id), "on it, as thick as it is drawn");
        assert_eq!(object_at(&d.slide, &theme, (600.0, 1006.0), 0.0), None);
        assert_eq!(object_at(&d.slide, &theme, (600.0, 1006.0), 5.0), Some(id), "beside it");
        // Beside it, over a box: the line. Under the box, or further from it: the box.
        let mut behind = Object::shape(sp_model::Shape::Rectangle);
        behind.frame = Some(SlideRect { x: 0.0, y: 900.0, w: 1000.0, h: 180.0 });
        let box_id = behind.id;
        d.slide.objects.insert(0, behind);
        assert_eq!(object_at(&d.slide, &theme, (600.0, 1006.0), 5.0), Some(id));
        assert_eq!(object_at(&d.slide, &theme, (600.0, 1012.0), 5.0), Some(box_id));
        // Beside a box there is nothing: a selection may be dragged out from there.
        assert_eq!(object_at(&d.slide, &theme, (500.0, 897.0), 5.0), None);
        d.slide.objects.reverse();
        assert_eq!(object_at(&d.slide, &theme, (600.0, 1000.0), 5.0), Some(box_id));
        d.slide.objects.reverse();
        // A plain line is a thin box: the same.
        d.slide.objects[1].frame = Some(SlideRect { x: 400.0, y: 998.0, w: 400.0, h: 4.0 });
        d.slide.objects[1].stroke = None;
        assert_eq!(object_at(&d.slide, &theme, (600.0, 1006.0), 5.0), Some(id));
        assert_eq!(object_at(&d.slide, &theme, (600.0, 1008.0), 5.0), Some(box_id));
        d = flat(0.0).0;
        // Turned upright.
        let (upright, id) = flat(90.0);
        assert_eq!(object_at(&upright.slide, &theme, (602.0, 1150.0), 0.0), Some(id));
        assert_eq!(object_at(&upright.slide, &theme, (602.0, 1250.0), 0.0), None);

        let frame = |d: &EditDraft| d.slide.objects[0].frame.unwrap();
        // Dragged by its middle it moves, also when it is selected; it stays flat.
        for _ in 0..2 {
            let y = frame(&d).y;
            d.press(&theme, (600.0, y), 10.0, false);
            assert!(matches!(d.drag, Some(Drag::Move { .. })), "{:?}", d.drag);
            d.drag_to((600.0, y + 30.0), false, false);
            d.release();
            assert_eq!(frame(&d), SlideRect { x: 400.0, y: y + 30.0, w: 400.0, h: 0.0 });
        }
        // By an end it gets longer, with its shape kept or not, and snapping to lines or not.
        for (keep, snap) in [(false, false), (true, false), (true, true)] {
            let from = frame(&d);
            d.press(&theme, (from.x + from.w, from.y), 10.0, false);
            assert!(matches!(d.drag, Some(Drag::Resize { handle: Handle::Right, .. })), "{:?}", d.drag);
            d.drag_to((from.x + from.w + 37.0, from.y + 50.0), keep, snap);
            d.release();
            let now = frame(&d);
            assert_eq!((now.x, now.y, now.h), (from.x, from.y, 0.0));
            assert!(now.w > from.w && now.w.is_finite());
        }
    }

    #[test]
    fn a_press_just_outside_a_selected_box_on_its_handle_resizes_it() {
        let mut d = draft();
        let theme = Theme::builtin();
        d.press(&theme, (960.0, 300.0), 5.0, false);
        d.release();
        let frame = object_frame(&d.slide, d.selected_object().unwrap(), &theme);
        // Outside the box, past its top-left corner, but within the handle's reach.
        d.press(&theme, (frame.x - 6.0, frame.y - 6.0), 10.0, false);
        d.drag_to((frame.x - 46.0, frame.y - 26.0), false, false);
        d.release();
        let now = object_frame(&d.slide, d.selected_object().unwrap(), &theme);
        assert_eq!((now.x, now.y, now.w), (frame.x - 40.0, frame.y - 20.0, frame.w + 40.0));
        // On a tiny box the nearest handle is the one taken.
        let small = SlideRect { x: 0.0, y: 0.0, w: 12.0, h: 12.0 };
        assert_eq!(handle_at(small, (12.0, 13.0), 10.0), Some(Handle::BottomRight));
    }

    #[test]
    fn resizing_keeps_the_opposite_side_still() {
        assert_eq!(resized(F, Handle::Right, (50.0, 999.0)), SlideRect { w: 450.0, ..F });
        assert_eq!(resized(F, Handle::TopLeft, (10.0, 20.0)), SlideRect { x: 110.0, y: 220.0, w: 390.0, h: 280.0 });
        assert_eq!(resized(F, Handle::Bottom, (999.0, -100.0)), SlideRect { h: 200.0, ..F });
    }

    #[test]
    fn a_corner_dragged_with_shift_keeps_the_boxs_shape() {
        // F is 400 x 300: four to three.
        let free = resized(F, Handle::BottomRight, (200.0, 30.0));
        let kept = same_shape(F, Handle::BottomRight, free);
        assert_eq!((kept.x, kept.y, kept.w, kept.h), (F.x, F.y, 600.0, 450.0));
        // The opposite corner stays put when the top-left is dragged.
        let free = resized(F, Handle::TopLeft, (-200.0, 0.0));
        let kept = same_shape(F, Handle::TopLeft, free);
        assert_eq!((kept.x + kept.w, kept.y + kept.h), (F.x + F.w, F.y + F.h));
        assert_eq!((kept.w, kept.h), (600.0, 450.0));
        // A side handle is left alone.
        let free = resized(F, Handle::Right, (200.0, 0.0));
        assert_eq!(same_shape(F, Handle::Right, free), free);
    }

    #[test]
    fn a_dragged_box_is_pulled_onto_the_slides_middle_and_other_boxes() {
        // A 400 x 300 box whose middle is 6 units left of the slide's middle and 5 above it.
        let near = SlideRect { x: SLIDE_WIDTH / 2.0 - 206.0, y: SLIDE_HEIGHT / 2.0 - 155.0, w: 400.0, h: 300.0 };
        let (frame, guides) = snapped(near, &[]);
        assert_eq!((frame.x + frame.w / 2.0, frame.y + frame.h / 2.0), (SLIDE_WIDTH / 2.0, SLIDE_HEIGHT / 2.0));
        assert_eq!(guides, [Guide::Down(SLIDE_WIDTH / 2.0), Guide::Across(SLIDE_HEIGHT / 2.0)]);
        // Far from every line it is left alone.
        let far = SlideRect { x: 333.0, y: 177.0, w: 400.0, h: 300.0 };
        assert_eq!(snapped(far, &[]), (far, Vec::new()));
        // Its left edge 8 units from another box's left edge: pulled to it.
        let other = SlideRect { x: 341.0, y: 600.0, w: 100.0, h: 100.0 };
        let (frame, guides) = snapped(far, &[other]);
        assert_eq!((frame.x, guides), (341.0, vec![Guide::Down(341.0)]));
        // Near the safe edge it is pulled onto that.
        // With the grid on, a box near one of its lines is pulled onto it.
        let by_grid = SlideRect { x: 245.0, y: 610.0, w: 300.0, h: 100.0 };
        assert_eq!(snapped(by_grid, &[]).0, by_grid);
        assert_eq!(snapped_on(by_grid, &[], true).0, SlideRect { x: 240.0, y: 600.0, ..by_grid });
        let (frame, guides) = snapped(SlideRect { x: SAFE_EDGE.0 + 9.0, y: 177.0, w: 400.0, h: 300.0 }, &[]);
        assert_eq!((frame.x, guides), (SAFE_EDGE.0, vec![Guide::Down(SAFE_EDGE.0)]));
    }

    #[test]
    fn a_dragged_edge_is_pulled_onto_lines_and_the_other_edges_stay() {
        // The right edge, 6 units short of the slide's middle, is pulled onto it.
        let frame = SlideRect { x: 300.0, y: 200.0, w: SLIDE_WIDTH / 2.0 - 306.0, h: 300.0 };
        let (pulled, guides) = snapped_resize(frame, Handle::Right, &[]);
        assert_eq!((pulled.x, pulled.x + pulled.w, pulled.y, pulled.h), (300.0, SLIDE_WIDTH / 2.0, 200.0, 300.0));
        assert_eq!(guides, [Guide::Down(SLIDE_WIDTH / 2.0)]);
        // A corner follows a line each way: here the safe edge at the top left.
        let frame = SlideRect { x: SAFE_EDGE.0 + 5.0, y: SAFE_EDGE.1 - 7.0, w: 400.0, h: 300.0 };
        let (pulled, guides) = snapped_resize(frame, Handle::TopLeft, &[]);
        assert_eq!((pulled.x, pulled.y), SAFE_EDGE);
        assert_eq!((pulled.x + pulled.w, pulled.y + pulled.h), (frame.x + 400.0, frame.y + 300.0));
        assert_eq!(guides.len(), 2);
        // The edges not being dragged are never moved, however near a line they are.
        let frame = SlideRect { x: 3.0, y: 200.0, w: 500.0, h: 300.0 };
        assert_eq!(snapped_resize(frame, Handle::Bottom, &[]).0, frame);
    }

    #[test]
    fn a_video_taken_off_the_slide_is_known_while_undo_can_bring_it_back() {
        let video = crate::test_folder::folder().join("Clip.mp4");
        let object = Object::image(video.to_string_lossy().into_owned(), "Clip".to_owned(), 16, 9);
        let mut draft = EditDraft::of_slide(Slide::new(Vec::new()), 0);
        assert!(!draft.steps_show_file(&video));
        draft.undo.push(Slide::new(vec![object]));
        assert!(draft.steps_show_file(&video), "to undo");
        assert!(draft.undo() && draft.undo.is_empty());
        assert!(!draft.steps_show_file(&video), "on the slide itself now");
        assert!(draft.redo());
        assert!(draft.steps_show_file(&video) && !draft.steps_show_file(&video.with_file_name("Other.mp4")));
    }

    #[test]
    fn several_objects_are_selected_moved_copied_and_deleted_together() {
        let mut d = draft();
        let theme = Theme::builtin();
        let (main, translation) = (d.slide.objects[0].id, d.slide.objects[1].id);
        // A click selects one; a click with Shift held adds another, and again takes it out.
        d.press(&theme, (960.0, 300.0), 5.0, false);
        d.release();
        d.press(&theme, (960.0, 700.0), 5.0, true);
        assert_eq!(d.selection(), [main, translation]);
        d.press(&theme, (960.0, 700.0), 5.0, true);
        assert_eq!(d.selection(), [main]);
        d.press(&theme, (960.0, 700.0), 5.0, true);

        // Dragging one of them moves both by the same amount.
        let before: Vec<SlideRect> = d.slide.objects.iter().map(|o| object_frame(&d.slide, o, &theme)).collect();
        d.press(&theme, (960.0, 300.0), 5.0, false);
        assert_eq!(d.selection().len(), 2);
        d.drag_to((1000.0, 333.0), false, false);
        d.release();
        for (object, was) in d.slide.objects.iter().zip(&before) {
            let now = object.frame.unwrap();
            assert_eq!((now.x - was.x, now.y - was.y), (40.0, 33.0));
        }

        // Copies land on top, offset, selected, and tied to no theme box.
        let copies = d.copied(&theme);
        d.paste(&copies);
        assert_eq!(d.slide.objects.len(), 4);
        assert_eq!(d.selection().len(), 2);
        assert!(d.slide.objects[2..].iter().all(|o| o.role.is_none() && d.is_selected(o.id)));
        assert_eq!(d.slide.objects[2].frame.unwrap().x, d.slide.objects[0].frame.unwrap().x + 40.0);

        // Delete removes every selected object, and one undo brings them back.
        assert!(d.delete_selected());
        assert_eq!(d.slide.objects.len(), 2);
        assert!(d.undo());
        assert_eq!(d.slide.objects.len(), 4);

        d.select_all();
        assert_eq!(d.selection().len(), 4);
    }

    #[test]
    fn dragging_a_rectangle_over_objects_selects_them() {
        let mut d = draft();
        let theme = Theme::builtin();
        let (main, translation) = (d.slide.objects[0].id, d.slide.objects[1].id);
        // From empty slide at the top left, down across the main box only.
        d.press(&theme, (10.0, 10.0), 5.0, false);
        d.drag_to((400.0, 300.0), false, true);
        assert_eq!(d.selection(), [main]);
        assert!(d.marquee.is_some());
        // Further down it reaches the translation too; drawing back lets it go again.
        d.drag_to((400.0, 800.0), false, true);
        assert_eq!(d.selection(), [main, translation]);
        d.drag_to((400.0, 300.0), false, true);
        assert_eq!(d.selection(), [main]);
        d.release();
        assert!(d.marquee.is_none());
        assert_eq!(d.selection(), [main]);
        // Nothing moved, and nothing was recorded to undo.
        assert!(!d.can_undo());
        // A plain click on empty slide still clears the selection.
        d.press(&theme, (10.0, 10.0), 5.0, false);
        d.release();
        assert!(d.selection().is_empty());
    }

    /// A box as one from a file that says everything of its look itself, as the theme has it where it
    /// is alike, with looks of their own on both its lines.
    pub(crate) fn with_looks_of_lines(theme: &Theme, object: &mut Object) -> Vec<sp_model::ParagraphStyle> {
        let box_look = theme.templates[0].style_for(&sp_model::Role::primary()).expect("the Main box").clone();
        let ObjectKind::Text { text, style, spans, paragraphs } = &mut object.kind else { panic!("words") };
        spans.clear();
        (*text, *style) = ("One\nTwo".to_owned(), TextStyle::all(&box_look));
        let own = |list, align| sp_model::ParagraphStyle {
            list: Some(list),
            align: Some(align),
            indent: Some(40.0),
            hang: Some(40.0),
            before: Some(12.0),
            line_height: Some(1.5),
            ..Default::default()
        };
        *paragraphs = vec![
            own(sp_model::ListStyle::Bullets, sp_model::Align::Left),
            own(sp_model::ListStyle::Numbers, sp_model::Align::Right),
        ];
        paragraphs.clone()
    }

    /// A change of a whole box leaves its lines what it doesn't say, and sets what it says on them all,
    /// also where the box has it already.
    #[test]
    fn a_look_for_the_box_is_for_its_lines_only_where_it_says_so() {
        let theme = Theme::builtin();
        let mut d = draft();
        let id = d.slide.objects[0].id;
        d.select_only(Some(id));
        let own = with_looks_of_lines(&theme, &mut d.slide.objects[0]);
        let aligned =
            |align| own.iter().map(|own| sp_model::ParagraphStyle { align, ..own.clone() }).collect::<Vec<_>>();
        assert!(d.restyle(&theme, |look| look.weight = 400));
        assert_eq!(d.slide.objects[0].paragraphs(), own);
        (d.typing, d.typing_range) = (Some(id), Some((0, 2)));
        assert!(d.restyle(&theme, |look| look.italic = true));
        assert_eq!(d.slide.objects[0].paragraphs(), own, "one word of it");
        (d.typing, d.typing_range) = (None, None);
        // The box stands in the middle: said again, its lines do too.
        assert!(d.restyle(&theme, |look| look.align = sp_model::Align::Center));
        assert_eq!(d.slide.objects[0].paragraphs(), aligned(None));
        assert!(!d.restyle(&theme, |look| look.align = sp_model::Align::Center), "nothing is left to change");
        // With several picked, the others keep and take the same.
        with_looks_of_lines(&theme, &mut d.slide.objects[1]);
        d.select_all();
        let change = |d: &mut EditDraft, change: &dyn Fn(&mut TextStyle), chosen: super::Chosen| {
            let before = d.selected_object().cloned().expect("picked");
            change(d.selected_object_mut().and_then(Object::text_style_mut).expect("words"));
            d.share_change(&theme, &before, &chosen);
            d.slide.objects[1].paragraphs().to_vec()
        };
        let none = super::Chosen::default;
        assert_eq!(change(&mut d, &|style| style.weight = Some(500), none()), own);
        assert_eq!(change(&mut d, &|style| style.align = None, none()), own, "as the theme has it is no change");
        assert_eq!(change(&mut d, &|style| style.align = Some(sp_model::Align::Right), none()), aligned(None));
        with_looks_of_lines(&theme, &mut d.slide.objects[1]);
        let look = d.slide.objects[0].text_style().map(|style| style.over(&theme.templates[0].boxes[0]));
        let chosen = super::Chosen { look, controls: vec!["align".to_owned()] };
        assert_eq!(change(&mut d, &|_| {}, chosen), aligned(None), "chosen though the first box had it");
    }

    #[test]
    fn a_change_to_the_first_selected_object_reaches_the_others() {
        let mut d = draft();
        let theme = Theme::builtin();
        d.select_all();
        let before = d.selected_object().unwrap().clone();
        // Make the first italic, half faded, and 30 units lower.
        let frame = object_frame(&d.slide, &before, &theme);
        let first = d.selected_object_mut().unwrap();
        first.opacity = 0.5;
        first.frame = Some(SlideRect { y: frame.y + 30.0, ..frame });
        let ObjectKind::Text { style, .. } = &mut first.kind else { panic!("a text object") };
        style.italic = Some(true);
        let other_before = object_frame(&d.slide, &d.slide.objects[1], &theme);
        d.share_change(&theme, &before, &super::Chosen::default());
        let other = &d.slide.objects[1];
        let ObjectKind::Text { style, .. } = &other.kind else { panic!("a text object") };
        assert_eq!((style.italic, other.opacity), (Some(true), 0.5));
        assert_eq!(other.frame.unwrap().y, other_before.y + 30.0);
        // Its own colour and size were not touched.
        assert_eq!((style.fill, style.size), (None, None));
    }

    /// A colour chosen that the first object picked has already goes to the others all the same;
    /// one nobody chose goes nowhere.
    #[test]
    fn what_was_chosen_reaches_the_others_though_the_first_had_it() {
        let theme = Theme::builtin();
        let mut d = draft();
        d.add_shape(sp_model::Shape::Ellipse);
        let first = d.selected.expect("added");
        d.add_shape(sp_model::Shape::Star);
        let second = d.selected.expect("added");
        d.select_only(Some(first));
        d.toggle_selected(second);
        let red = Some(sp_model::Rgba::rgb(200, 0, 0));
        d.selected_object_mut().expect("picked").fill = red;
        let before = d.selected_object().cloned().expect("picked");
        let fill = |d: &EditDraft| d.slide.objects.iter().find(|o| o.id == second).expect("there").fill;
        d.share_change(&theme, &before, &super::Chosen::default());
        assert_ne!(fill(&d), red);
        d.share_change(&theme, &before, &super::Chosen { controls: vec!["fill".to_owned()], ..Default::default() });
        assert_eq!(fill(&d), red);
    }

    /// A line's colour chosen for several boxes leaves none of them a line that runs on to another,
    /// also one that had that colour first. A width leaves each its colours.
    #[test]
    fn a_line_colour_chosen_for_several_takes_the_gradients_of_all_their_lines() {
        use sp_model::{Gradient, GradientKind, LineLook, Rgba, StrokeLook};
        let theme = Theme::builtin();
        let (red, blue) = (Rgba::rgb(200, 0, 0), Rgba::rgb(0, 0, 200));
        let runs = Gradient { kind: GradientKind::Linear, to: Rgba::BLACK, ..Gradient::default() };
        let look = LineLook { gradient: Some(runs), ..LineLook::default() };
        let after = |second: Rgba, now: StrokeLook, controls: &[&str]| {
            let mut d = draft();
            let mut ids = Vec::new();
            for color in [red, second] {
                d.add_shape(sp_model::Shape::Ellipse);
                ids.push(d.selected.expect("added"));
                let object = d.selected_object_mut().expect("added");
                object.stroke = Some(StrokeLook { width: 4.0, color });
                object.set_line_look(look.clone());
            }
            d.select_only(Some(ids[0]));
            d.toggle_selected(ids[1]);
            let before = d.selected_object().cloned().expect("picked");
            d.selected_object_mut().expect("picked").stroke = Some(now);
            let controls = controls.iter().map(|name| (*name).to_owned()).collect();
            d.share_change(&theme, &before, &super::Chosen { controls, ..Default::default() });
            let other = d.slide.objects.iter().find(|object| object.id == ids[1]).expect("there");
            (other.stroke.map(|line| line.color), other.line_look.is_some())
        };
        let line = |color, width| StrokeLook { width, color };
        assert_eq!(after(red, line(blue, 4.0), &["box outline"]), (Some(blue), false));
        assert_eq!(after(blue, line(blue, 4.0), &["box outline"]), (Some(blue), false), "its first colour already");
        assert_eq!(after(blue, line(red, 4.0), &["box outline"]), (Some(red), false), "the first had it already");
        assert_eq!(after(red, line(red, 9.0), &[]), (Some(red), true), "only wider");
    }

    /// Of an outline, a shadow, a gradient and a build, a click on what the first box has already gives
    /// the others that one value, and nothing to a box without one; the same for the words'.
    #[test]
    fn a_value_the_first_box_had_already_goes_alone_and_makes_nothing_new() {
        use sp_model::{Build, BuildEffect, Gradient, GradientKind, Rgba, Shadow, StrokeLook};
        let theme = Theme::builtin();
        let mut d = draft();
        let mut ids = Vec::new();
        for _ in 0..3 {
            d.add_shape(sp_model::Shape::Ellipse);
            ids.push(d.selected.expect("added"));
        }
        let (red, blue) = (Rgba::rgb(200, 0, 0), Rgba::rgb(0, 0, 200));
        let linear = Gradient { kind: GradientKind::Linear, to: red, angle: 45.0, ..Default::default() };
        let radial = Gradient { kind: GradientKind::Radial, to: blue, angle: 10.0, ..Default::default() };
        let click = Build { on_click: true, seconds: 2.0, ..Build::of(BuildEffect::Fly) };
        let other = Build { seconds: 1.0, ..Build::of(BuildEffect::Dissolve) };
        let looks = [
            (
                Some(StrokeLook { width: 4.0, color: red }),
                Some(Shadow { color: red, ..Shadow::default() }),
                linear.clone(),
                click,
            ),
            (
                Some(StrokeLook { width: 9.0, color: blue }),
                Some(Shadow { blur: 3.0, ..Shadow::default() }),
                radial.clone(),
                other,
            ),
        ];
        for (id, (stroke, shadow, gradient, build)) in ids.iter().zip(looks) {
            let object = d.slide.objects.iter_mut().find(|object| object.id == *id).expect("there");
            (object.stroke, object.shadow) = (stroke, shadow);
            (object.gradient, object.build_in) = (Some(gradient), Some(build));
        }
        let bare = d.slide.objects.iter_mut().find(|object| object.id == ids[2]).expect("there");
        (bare.stroke, bare.shadow, bare.gradient, bare.build_in) = (None, None, None, None);
        let bare = bare.clone();
        d.select_only(Some(ids[0]));
        d.toggle_selected(ids[1]);
        d.toggle_selected(ids[2]);
        let before = d.selected_object().cloned().expect("picked");
        let controls = ["box outline", "box shadow", "fill gradient", "build in start"].map(str::to_owned).to_vec();
        d.share_change(&theme, &before, &super::Chosen { controls, ..Default::default() });
        let there = |d: &EditDraft, id| d.slide.objects.iter().find(|object| object.id == id).cloned().expect("there");
        let second = there(&d, ids[1]);
        assert_eq!(second.stroke, Some(StrokeLook { width: 9.0, color: red }));
        assert_eq!(second.shadow, Some(Shadow { color: red, blur: 3.0, ..Shadow::default() }));
        assert_eq!(second.gradient, Some(Gradient { to: red, ..radial.clone() }));
        assert_eq!(second.build_in, Some(Build { on_click: true, ..other }));
        assert_eq!(there(&d, ids[2]), bare);

        let mut look = theme.templates[0].boxes[0].clone();
        (look.shadow, look.gradient, look.line_fill.on) = (true, linear, true);
        look.shadow_look.color = red;
        let controls = ["text shadow", "text gradient", "line fill"].map(str::to_owned).to_vec();
        let chosen = super::Chosen { look: Some(look), controls };
        let mut own = theme.templates[0].boxes[1].clone();
        (own.shadow, own.gradient, own.line_fill.on) = (false, Gradient::default(), false);
        let had = own.clone();
        chosen.give_look(&mut own);
        assert_eq!(own, had);
        (own.shadow, own.gradient) = (true, radial.clone());
        let blur = own.shadow_look.blur;
        chosen.give_look(&mut own);
        assert_eq!((own.shadow_look.color, own.shadow_look.blur), (red, blur));
        assert_eq!(own.gradient, Gradient { to: red, ..radial });
    }

    /// A size below the least a box shrinks its words to takes that down with it; a step back gives
    /// it back, also once the theme was changed from outside the editor meanwhile.
    #[test]
    fn undo_on_a_template_gives_back_the_least_size() {
        use sp_model::Role;
        let mut template = Theme::builtin().templates[0].clone();
        let mut d = EditDraft::of_template(&template, 0);
        let main = d.slide.objects.iter().find(|object| object.role == Some(Role::primary())).map(|o| o.id);
        d.select_only(main);
        let sizes = |template: &sp_model::ThemeTemplate| {
            let look = template.style_for(&Role::primary()).expect("the Main box");
            (look.size, look.min_size)
        };
        let (size, least) = sizes(&template);
        assert!(least > 12.0 && size > least);
        let theme = Theme { templates: vec![template.clone()], ..Theme::builtin() };
        let before = d.slide.clone();
        d.record();
        assert!(d.restyle(&theme, |look| look.size = 12.0));
        template = super::template_from_draft(&template, &before, &mut d);
        assert_eq!(sizes(&template), (12.0, 12.0));
        let (undo, redo) = (d.undo.clone(), d.redo.clone());
        d = EditDraft { undo, redo, ..EditDraft::of_template(&template, 0).going_on(&d) };
        for (redo, wanted) in [(false, (size, least)), (true, (12.0, 12.0)), (false, (size, least))] {
            let before = d.slide.clone();
            assert!(if redo { d.redo() } else { d.undo() });
            template = super::template_from_draft(&template, &before, &mut d);
            d.stepped = false;
            assert_eq!(sizes(&template), wanted);
        }
    }

    /// In the Theme Editor the template takes each change at once: a step back still gives the
    /// box the look it had, and no more than the last change is undone.
    #[test]
    fn undo_on_a_template_gives_back_the_boxs_whole_look() {
        use sp_model::{Align, Role, VAlign};
        let mut template = Theme::builtin().templates[0].clone();
        let mut d = EditDraft::of_template(&template, 0);
        let main = d.slide.objects.iter().find(|object| object.role == Some(Role::primary())).map(|o| o.id);
        d.select_only(main);
        let lined_up = |template: &sp_model::ThemeTemplate| {
            let look = template.style_for(&Role::primary()).expect("the Main box");
            (look.align, look.valign)
        };
        assert_eq!(lined_up(&template), (Align::Center, VAlign::Middle));
        let changes: [fn(&mut sp_model::BoxStyle); 2] =
            [|look| look.align = Align::Left, |look| look.valign = VAlign::Top];
        for change in changes {
            let theme = Theme { templates: vec![template.clone()], ..Theme::builtin() };
            let before = d.slide.clone();
            d.record();
            assert!(d.restyle(&theme, change));
            template = super::template_from_draft(&template, &before, &mut d);
        }
        assert_eq!(lined_up(&template), (Align::Left, VAlign::Top));
        let mut step = |redo: bool| {
            let before = d.slide.clone();
            assert!(if redo { d.redo() } else { d.undo() });
            template = super::template_from_draft(&template, &before, &mut d);
            d.stepped = false;
            lined_up(&template)
        };
        assert_eq!(step(false), (Align::Left, VAlign::Middle));
        assert_eq!(step(false), (Align::Center, VAlign::Middle));
        assert_eq!(step(true), (Align::Left, VAlign::Middle));
        assert_eq!(step(true), (Align::Left, VAlign::Top));
    }

    #[test]
    fn an_object_dragged_in_the_list_moves_in_the_stack() {
        let mut d = draft();
        let names = |d: &EditDraft| d.slide.objects.iter().rev().map(|o| o.name.clone()).collect::<Vec<_>>();
        for (index, object) in d.slide.objects.iter_mut().enumerate() {
            object.name = format!("o{index}");
        }
        // The list runs front to back, so the last object is listed first.
        assert_eq!(names(&d), ["o1", "o0"]);
        let back = d.slide.objects[0].id;
        assert!(d.move_in_stack(back, 0));
        assert_eq!(names(&d), ["o0", "o1"]);
        // Dropped where it already is, nothing changes.
        assert!(!d.move_in_stack(back, 0));
        assert!(!d.move_in_stack(back, 1));
        assert!(d.move_in_stack(back, 2));
        assert_eq!(names(&d), ["o1", "o0"]);
        // Each move is a step of its own.
        assert_eq!(d.undo_depth(), 2);
    }

    #[test]
    fn on_a_themes_layout_a_shape_goes_past_the_text_boxes_all_at_once() {
        let theme = Theme::builtin();
        let mut d = EditDraft::of_template(&theme.templates[0], 0);
        assert!(d.layered);
        let names = |d: &EditDraft| d.slide.objects.iter().rev().map(|o| o.name.clone()).collect::<Vec<_>>();
        // A new shape, behind the words as the theme keeps it.
        d.add_shape(sp_model::Shape::Rectangle);
        let shape = d.selected.expect("picked");
        d.keep_layers(|id| id == shape);
        assert_eq!(names(&d), ["Reference", "Translation", "Main", "Rectangle"]);
        // In the list: between two boxes is nearest the top or the bottom of them; a box can't
        // leave them.
        assert_eq!((d.stack_slot(shape, 1), d.stack_slot(shape, 2), d.stack_slot(shape, 4)), (0, 3, 4));
        let main = d.slide.objects[1].id;
        assert_eq!((d.stack_slot(main, 0), d.stack_slot(main, 4)), (0, 3));
        assert!(d.move_in_stack(shape, 1));
        assert_eq!(names(&d), ["Rectangle", "Reference", "Translation", "Main"]);
        assert!(d.move_in_stack(main, 0), "to the top of the boxes");
        assert_eq!(names(&d), ["Rectangle", "Main", "Reference", "Translation"]);
        // Bring Forward and Send Backward: past every box at once, and a box no further.
        d.select_only(Some(main));
        assert!(!d.restack(true), "the shape is in front of it");
        d.select_only(Some(shape));
        assert!(d.restack(false));
        assert_eq!(names(&d), ["Main", "Reference", "Translation", "Rectangle"]);
        assert!(!d.restack(false), "at the back");
        assert!(d.restack(true));
        assert_eq!(names(&d).first().map(String::as_str), Some("Rectangle"));
        // To the back and to the front, likewise; a box to the front of the boxes only.
        assert!(d.move_to_end_of_stack(false));
        assert_eq!(names(&d).last().map(String::as_str), Some("Rectangle"));
        d.select_only(Some(main));
        assert!(d.move_to_end_of_stack(false));
        assert_eq!(names(&d), ["Reference", "Translation", "Main", "Rectangle"]);
        // A shape with a box behind it is in front of the words; a new one starts behind them.
        let mut logo = sp_model::Object::shape(sp_model::Shape::Ellipse);
        logo.name = "Logo".to_owned();
        let logo_id = logo.id;
        d.slide.objects.insert(2, logo);
        d.keep_layers(|_| false);
        assert_eq!(names(&d), ["Logo", "Reference", "Translation", "Main", "Rectangle"]);
        assert_eq!(d.slide.objects.last().map(|o| o.id), Some(logo_id));
        let mut star = sp_model::Object::shape(sp_model::Shape::Star);
        star.name = "Star".to_owned();
        let star_id = star.id;
        d.slide.objects.push(star);
        d.keep_layers(|id| id == star_id);
        assert_eq!(names(&d), ["Logo", "Reference", "Translation", "Main", "Star", "Rectangle"]);
        // A song's slide has no such rule.
        let song = draft();
        let back = song.slide.objects[0].id;
        assert_eq!(song.stack_slot(back, 1), 1);
    }

    /// A rectangle's corner set with several picked goes to the other rectangles, which become
    /// sharp or rounded with it; a star picked with them stays a star. Another shape chosen from
    /// the list still goes to every shape. And a corner alone is a step Undo takes back.
    #[test]
    fn a_corner_set_with_several_picked_goes_to_the_other_rectangles_only() {
        use sp_model::Shape;
        let theme = Theme::builtin();
        let mut d = draft();
        let mut ids = Vec::new();
        for shape in [Shape::RoundedRect, Shape::Rectangle, Shape::RoundedRect, Shape::Star] {
            d.add_shape(shape);
            ids.push(d.selected.expect("added"));
        }
        d.select_only(Some(ids[0]));
        ids[1..].iter().for_each(|id| d.toggle_selected(*id));
        let kinds = |d: &EditDraft| -> Vec<ObjectKind> {
            ids.iter().map(|id| d.slide.objects.iter().find(|o| o.id == *id).expect("there").kind.clone()).collect()
        };
        let shape = |shape, corner| ObjectKind::Shape { shape, corner };
        let change = |d: &mut EditDraft, change: &dyn Fn(&mut ObjectKind)| {
            let before = d.selected_object().cloned().expect("picked");
            d.record();
            change(&mut d.selected_object_mut().expect("picked").kind);
            d.share_change(&theme, &before, &super::Chosen::default());
        };
        // Rounder: every rectangle, the plain one too.
        change(&mut d, &|kind| kind.set_corner(0.4));
        let round = shape(Shape::RoundedRect, Some(0.4));
        assert_eq!(kinds(&d), [round.clone(), round.clone(), round.clone(), shape(Shape::Star, None)]);
        // Sharp: every rectangle is the plain one.
        let depth = d.undo_depth();
        change(&mut d, &|kind| kind.set_corner(0.0));
        let plain = shape(Shape::Rectangle, None);
        assert_eq!(kinds(&d), [plain.clone(), plain.clone(), plain.clone(), shape(Shape::Star, None)]);
        // The corner alone was a change: one step, which Undo takes back for them all.
        assert_eq!(d.undo_depth(), depth + 1);
        assert!(d.undo());
        assert_eq!(kinds(&d), [round.clone(), round.clone(), round.clone(), shape(Shape::Star, None)]);
        assert!(d.redo());
        // The rounded rectangle chosen from the list has its usual corner, and goes to every shape.
        change(&mut d, &|kind| kind.set_shape(Shape::RoundedRect));
        assert!(kinds(&d).iter().all(|kind| *kind == shape(Shape::RoundedRect, None)), "{:?}", kinds(&d));
        // So does any other shape.
        change(&mut d, &|kind| kind.set_shape(Shape::Ellipse));
        assert!(kinds(&d).iter().all(|kind| *kind == shape(Shape::Ellipse, None)), "{:?}", kinds(&d));
    }

    #[test]
    fn menu_changes_restyle_retext_restack_and_lock_the_selection() {
        let theme = Theme::builtin();
        let mut d = draft();
        let (back, front) = (d.slide.objects[0].id, d.slide.objects[1].id);
        d.select_only(Some(back));
        assert!(d.restyle(&theme, |look| look.weight = 400));
        let ObjectKind::Text { style, .. } = &d.slide.objects[0].kind else { panic!("a text object") };
        assert_eq!((style.weight, style.size), (Some(400), None), "only what changed is kept");
        // Setting it back to the theme's own look leaves nothing of its own.
        assert!(d.restyle(&theme, |look| look.weight = 700));
        let ObjectKind::Text { style, .. } = &d.slide.objects[0].kind else { panic!("a text object") };
        assert!(style.is_default());
        assert!(d.retext(str::to_uppercase));
        assert!(d.slide.objects[0].as_text().is_some_and(|text| text == text.to_uppercase()));
        assert!(d.move_to_end_of_stack(true));
        assert_eq!(d.slide.objects.last().map(|o| o.id), Some(back));
        assert!(d.move_to_end_of_stack(false));
        assert_eq!(d.slide.objects[0].id, back);
        assert!(d.lock(true));
        assert!(d.slide.objects.iter().any(|o| o.id == back && o.locked));
        assert!(d.slide.objects.iter().any(|o| o.id == front && !o.locked));
        assert!(d.lock(false));
        assert!(d.slide.objects.iter().all(|o| !o.locked));
    }

    #[test]
    fn controls_style_the_selected_words_or_the_whole_box_and_each_is_one_undo_step() {
        let theme = Theme::builtin();
        let mut d = draft();
        let id = d.slide.objects[0].id;
        d.select_only(Some(id));
        // "Main words": words 5..10 selected while typing in the box.
        d.typing = Some(id);
        d.typing_range = Some((5, 10));
        let before = d.slide.clone();
        d.record();
        assert!(d.restyle(&theme, |look| look.italic = true));
        let ObjectKind::Text { style, spans, .. } = &d.slide.objects[0].kind else { panic!("a text object") };
        assert!(style.is_default(), "the box is not touched");
        assert_eq!(spans.len(), 1);
        assert_eq!((spans[0].start, spans[0].end, spans[0].style.italic), (5, 10, Some(true)));
        // What the controls show for those words, and for a range that is only partly italic.
        let (look, mixed) = d.look_shown(&theme).unwrap();
        assert!(look.italic && !mixed.italic);
        d.typing_range = Some((0, 10));
        let (_, mixed) = d.look_shown(&theme).unwrap();
        assert!(mixed.italic, "some of the words are italic and some are not");
        // One Undo takes the styling back.
        assert!(d.undo());
        assert_eq!(d.slide, before);
        // Only a caret: the whole box, and every word takes it.
        d.redo();
        d.typing_range = Some((3, 3));
        d.record();
        assert!(d.restyle(&theme, |look| look.italic = true));
        let ObjectKind::Text { style, spans, .. } = &d.slide.objects[0].kind else { panic!("a text object") };
        assert!(spans.is_empty(), "the words gave the look up");
        assert_eq!(style.italic, Some(true));
    }

    #[test]
    fn the_selection_lines_up_with_the_slide_and_flips() {
        let mut d = draft();
        d.add_shape(sp_model::Shape::Star);
        let theme = Theme::builtin();
        let frame = |d: &EditDraft| d.selected_object().and_then(|o| o.frame).unwrap();
        assert!(d.align_to_slide(&theme, 2));
        assert_eq!(frame(&d).x + frame(&d).w, SLIDE_WIDTH);
        assert!(d.align_to_slide(&theme, 3));
        assert_eq!(frame(&d).y, 0.0);
        assert!(!d.align_to_slide(&theme, 3), "already there");
        d.flip(true);
        assert!(d.selected_object().is_some_and(|o| o.flip_h && !o.flip_v));
        d.undo();
        assert!(d.selected_object().is_some_and(|o| !o.flip_h));
    }

    #[test]
    fn a_shape_is_added_in_front_selected_and_named_after_its_kind() {
        let mut d = draft();
        d.add_shape(sp_model::Shape::Star);
        d.add_shape(sp_model::Shape::Star);
        let last = d.slide.objects.last().unwrap();
        assert_eq!((last.name.as_str(), d.selected), ("Star 2", Some(last.id)));
        assert!(d.undo());
        assert_eq!(d.slide.objects.last().unwrap().name, "Star");
    }

    #[test]
    fn three_objects_are_spread_out_evenly() {
        let theme = Theme::builtin();
        let mut d = draft();
        d.slide.objects.clear();
        for x in [0.0, 300.0, 1000.0] {
            let mut shape = Object::shape(sp_model::Shape::Rectangle);
            shape.frame = Some(SlideRect { x, y: 100.0, w: 100.0, h: 100.0 });
            d.slide.objects.push(shape);
        }
        d.select_all();
        assert!(d.distribute(&theme, true));
        let xs: Vec<f32> = d.slide.objects.iter().map(|o| o.frame.unwrap().x).collect();
        assert_eq!(xs, [0.0, 500.0, 1000.0]);
        assert!(!d.distribute(&theme, true), "already even");
    }

    #[test]
    fn locked_and_hidden_objects_let_clicks_through() {
        let mut d = draft();
        let theme = Theme::builtin();
        let (main, translation) = (d.slide.objects[0].id, d.slide.objects[1].id);
        assert_eq!(object_at(&d.slide, &theme, (960.0, 300.0), 0.0), Some(main));
        d.slide.objects[0].locked = true;
        assert_eq!(object_at(&d.slide, &theme, (960.0, 300.0), 0.0), None);
        d.slide.objects[1].hidden = true;
        assert_eq!(object_at(&d.slide, &theme, (960.0, 700.0), 0.0), None);
        let _ = translation;
    }

    #[test]
    fn resizing_stops_at_the_smallest_size_without_flipping() {
        let squeezed = resized(F, Handle::Left, (5000.0, 0.0));
        assert_eq!(squeezed, SlideRect { x: 500.0 - MIN_SIDE, w: MIN_SIDE, ..F });
        let squeezed = resized(F, Handle::Top, (0.0, 5000.0));
        assert_eq!(squeezed, SlideRect { y: 500.0 - MIN_SIDE, h: MIN_SIDE, ..F });
        let squeezed = resized(F, Handle::BottomRight, (-5000.0, -5000.0));
        assert_eq!(squeezed, SlideRect { w: MIN_SIDE, h: MIN_SIDE, ..F });
    }

    #[test]
    fn a_turned_frame_is_hit_where_it_is_drawn() {
        // A wide, flat frame turned a quarter stands tall and narrow about the same centre.
        let flat = SlideRect { x: 100.0, y: 300.0, w: 400.0, h: 40.0 };
        assert!(contains(flat, 0.0, (120.0, 320.0)));
        assert!(!contains(flat, 90.0, (120.0, 320.0)));
        assert!(contains(flat, 90.0, (300.0, 150.0)));
        assert!(!contains(flat, 0.0, (300.0, 150.0)));
    }

    #[test]
    fn the_topmost_object_under_the_pointer_is_found() {
        let theme = Theme::builtin();
        let mut d = draft();
        let main = d.slide.objects[0].id;
        let translation = d.slide.objects[1].id;
        assert_eq!(object_at(&d.slide, &theme, (960.0, 300.0), 0.0), Some(main));
        assert_eq!(object_at(&d.slide, &theme, (960.0, 700.0), 0.0), Some(translation));
        assert_eq!(object_at(&d.slide, &theme, (5.0, 5.0), 0.0), None);
        // Where two overlap, the one drawn last is on top.
        d.slide.objects[1].frame = Some(SlideRect { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 });
        assert_eq!(object_at(&d.slide, &theme, (960.0, 300.0), 0.0), Some(translation));
    }

    #[test]
    fn dragging_an_object_moves_it_and_is_one_undo_step() {
        let theme = Theme::builtin();
        let mut d = draft();
        let original = d.slide.clone();
        d.press(&theme, (960.0, 300.0), 8.0, false);
        assert_eq!(d.selected, Some(d.slide.objects[0].id));
        assert!(d.drag_to((970.0, 310.0), false, false));
        assert!(d.drag_to((1000.0, 350.0), false, false));
        d.release();
        let themed = theme.templates[0].boxes[0].rect;
        assert_eq!(d.slide.objects[0].frame, Some(SlideRect { x: themed.x + 40.0, y: themed.y + 50.0, ..themed }));
        assert!(d.undo());
        assert_eq!(d.slide, original, "one undo puts the whole drag back");
        assert!(!d.undo());
        assert!(d.redo());
        assert_eq!(d.slide.objects[0].frame.map(|f| f.x), Some(themed.x + 40.0));
    }

    #[test]
    fn dragging_a_handle_resizes_the_selected_object() {
        let theme = Theme::builtin();
        let mut d = draft();
        d.press(&theme, (960.0, 300.0), 8.0, false);
        d.release();
        let themed = theme.templates[0].boxes[0].rect;
        let corner = (themed.x + themed.w, themed.y + themed.h);
        d.press(&theme, corner, 8.0, false);
        assert!(matches!(d.drag, Some(Drag::Resize { handle: Handle::BottomRight, .. })));
        d.drag_to((corner.0 - 100.0, corner.1 + 60.0), false, false);
        assert_eq!(d.slide.objects[0].frame, Some(SlideRect { w: themed.w - 100.0, h: themed.h + 60.0, ..themed }));
    }

    #[test]
    fn pressing_empty_slide_clears_the_selection_and_a_press_without_a_drag_changes_nothing() {
        let theme = Theme::builtin();
        let mut d = draft();
        let original = d.slide.clone();
        d.press(&theme, (960.0, 300.0), 8.0, false);
        d.release();
        assert!(d.selected.is_some());
        assert_eq!(d.slide, original);
        assert!(!d.can_undo());
        d.press(&theme, (5.0, 5.0), 8.0, false);
        assert_eq!(d.selected, None);
        assert!(!d.drag_to((50.0, 50.0), false, false));
    }

    #[test]
    fn adding_deleting_and_restacking() {
        let mut d = draft();
        d.add_text();
        assert_eq!(d.slide.objects.len(), 3);
        assert_eq!(d.selected, Some(d.slide.objects[2].id));
        assert!(d.slide.objects[2].frame.is_some() && d.slide.objects[2].role.is_none());
        assert!(d.restack(false));
        assert_eq!(d.selected, Some(d.slide.objects[1].id));
        assert!(d.restack(false));
        assert!(!d.restack(false), "already at the bottom");
        assert!(d.delete_selected());
        assert_eq!(d.slide.objects.len(), 2);
        assert!(!d.delete_selected(), "nothing is selected now");
        // Undo walks back through delete, the two moves and the add.
        for _ in 0..4 {
            assert!(d.undo());
        }
        assert_eq!(d.slide.objects.len(), 2);
        assert!(!d.can_undo());
    }

    #[test]
    fn reset_gives_the_object_back_to_the_theme() {
        let theme = Theme::builtin();
        let mut d = draft();
        d.press(&theme, (960.0, 300.0), 8.0, false);
        assert!(!d.reset_to_theme(), "nothing to reset yet");
        d.drag_to((900.0, 300.0), false, false);
        d.release();
        d.selected_object_mut().unwrap().rotation = 12.0;
        assert!(d.reset_to_theme());
        let object = d.selected_object().unwrap();
        assert_eq!((object.frame, object.rotation, object.opacity), (None, 0.0, 1.0));
    }

    #[test]
    fn a_run_of_quick_changes_is_one_undo_step() {
        let mut d = draft();
        let first = d.slide.clone();
        for (i, now) in [10.0, 10.3, 10.6, 10.9].into_iter().enumerate() {
            let before = d.slide.clone();
            d.slide.objects[0].kind = ObjectKind::Text {
                text: "a".repeat(i + 1),
                style: TextStyle::default(),
                spans: Vec::new(),
                paragraphs: Vec::new(),
            };
            d.record_run(before, now);
        }
        // A pause, then more typing: a second step.
        let before = d.slide.clone();
        d.slide.objects[0].kind = ObjectKind::Text {
            text: "later".to_owned(),
            style: TextStyle::default(),
            spans: Vec::new(),
            paragraphs: Vec::new(),
        };
        d.record_run(before, 13.0);
        assert!(d.undo());
        assert_eq!(d.slide.objects[0].as_text(), Some("aaaa"));
        assert!(d.undo());
        assert_eq!(d.slide, first);
        assert!(!d.undo());
    }

    /// A command that changes what the editor has open leaves the operator typing: the box, the
    /// caret, the selection and a name half typed stay, unless what they are of has gone.
    #[test]
    fn a_draft_made_again_goes_on_with_what_is_being_typed() {
        let mut was = draft();
        let other = Object::shape(sp_model::Shape::Rectangle);
        was.slide.objects.push(other.clone());
        let id = was.slide.objects[0].id;
        was.typing = Some(id);
        was.selected = Some(id);
        was.typing_caret = crate::type_on_slide::Caret { anchor: 1, focus: 3, ..Default::default() };
        was.typing_range = Some((1, 3));
        was.typing_backup = Some(("Before".to_owned(), Vec::new(), Vec::new()));
        let again = |was: &EditDraft, change: &dyn Fn(&mut Slide)| {
            let mut now = draft();
            now.slide = was.slide.clone();
            change(&mut now.slide);
            now.going_on(was)
        };
        // Another object changed: typing goes on just as it was.
        let now = again(&was, &|slide| slide.objects.last_mut().expect("the bar").opacity = 0.5);
        assert_eq!((now.typing, now.selected, now.typing_range), (Some(id), Some(id), Some((1, 3))));
        assert_eq!((now.typing_caret.anchor, now.typing_caret.focus), (1, 3));
        assert_eq!(now.typing_backup, Some(("Before".to_owned(), Vec::new(), Vec::new())), "Escape as before");
        assert_eq!(now.slide.objects.last().expect("the bar").opacity, 0.5);
        // Its own words changed by the command: Escape goes back to those, not to older ones.
        let now = again(&was, &|slide| {
            if let ObjectKind::Text { text, .. } = &mut slide.objects[0].kind {
                "New".clone_into(text);
            }
        });
        assert_eq!((now.typing, now.typing_backup), (Some(id), Some(("New".to_owned(), Vec::new(), Vec::new()))));
        // Only picked, nothing typed: still picked, so Escape lets go of it and doesn't clear.
        let typing = was.typing.take();
        was.also = vec![other.id];
        let now = again(&was, &|slide| slide.objects[0].hidden = true);
        assert_eq!((now.typing, now.selected, now.also), (None, Some(id), vec![other.id]));
        let now = again(&was, &|slide| slide.objects.retain(|object| object.id != id));
        assert_eq!((now.selected, now.also), (None, vec![other.id]), "gone, so not picked");
        was.also.clear();
        was.typing = typing;
        // The box is gone: nothing is typed in.
        let now = again(&was, &|slide| slide.objects.retain(|object| object.id != id));
        assert_eq!((now.typing, now.selected), (None, None));
        // A name half typed.
        was.typing = None;
        was.renaming = Some((other.id, "Half a na".to_owned()));
        let mut now = draft();
        now.slide = was.slide.clone();
        assert_eq!(now.clone().going_on(&was).renaming, was.renaming);
        // Another slide's draft takes nothing over.
        now.at.slide += 1;
        assert_eq!(now.going_on(&was).renaming, None);
    }

    /// The same in the Theme Editor, whose boxes for words get new ids with each draft.
    #[test]
    fn a_templates_box_keeps_the_name_being_typed_for_it() {
        let theme = Theme::builtin();
        let template = theme.templates.iter().find(|template| !template.boxes.is_empty()).expect("a box for words");
        let mut was = EditDraft::of_template(template, 0);
        let main = was.slide.objects.iter().find(|object| object.role.is_some()).expect("a box").clone();
        was.renaming = Some((main.id, "Half".to_owned()));
        let now = EditDraft::of_template(template, 0).going_on(&was);
        assert_eq!(now.renaming, was.renaming);
        let kept = now.slide.objects.iter().find(|object| object.id == main.id).expect("the box");
        assert_eq!(kept.role, main.role);
    }
}
