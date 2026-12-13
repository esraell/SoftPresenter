//! The app's icons, drawn with lines and shapes so they are sharp at any size and never depend
//! on which fonts a computer has. Every icon is drawn inside a square.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// The whole set is kept, though parts of the app that use some of them are not built yet.
#[cfg_attr(not(test), allow(dead_code))]
pub enum Icon {
    Search,
    Theme,
    Play,
    Pause,
    Pencil,
    Reflow,
    Book,
    More,
    Picture,
    Look,
    Live,
    Status,
    Plus,
    ChevronUp,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    Gear,
    /// Two sliders, one over the other: Settings, in the bar along the top.
    Sliders,
    Document,
    Library,
    Note,
    Message,
    Layers,
    Megaphone,
    Slide,
    Camera,
    Close,
    Back,
    Undo,
    Redo,
    ToEnd,
    Flag,
    Stage,
    Clock,
    SlideShow,
    Notes,
    Arrangement,
    Timeline,
    Target,
    Transition,
    Cut,
    Dissolve,
    Grid,
    Rows,
    Options,
    Sidebar,
    Trash,
    /// Two arrows chasing each other round: plays again from the start.
    Loop,
    /// A speaker with sound coming from it, and the same speaker struck through.
    Sound,
    Muted,
    /// A tick: the one that is open, or in use.
    Check,
    /// An arrow coming down onto a line: bring something in.
    Import,
    /// An arrow into a folder: import it as libraries.
    ImportFolder,
    /// A book with a downward arrow: songbooks to download.
    SongbookDownload,
    /// A list with a dot before each line: a playlist.
    Playlist,
    /// A table: a heading row and columns.
    Table,
    /// A frame with a play mark: a video.
    Film,
    /// Pictures one behind another: a media playlist.
    Stack,
    /// Three lines, the last shorter: the notices' status button.
    Notices,
    /// A display on a short stand: Settings › Screens.
    Display,
    /// A phone seen from the front: Settings › AirPlay.
    Phone,
    /// Three dots in a row: Settings › Groups.
    Dots,
    /// A globe: Settings › Language.
    Globe,
    /// Two links of a chain: Settings › Integrations.
    Link,
    /// A four-pointed star: Settings › AI assistants.
    Sparkle,
    /// A phone with a wave beside it: Settings › Phone remote.
    PhoneWave,
    /// A keyboard: Settings › Keys.
    Keyboard,
    /// A prompt and a cursor: Settings › Command line.
    Prompt,
    /// A page with its corner folded: Settings › Song files.
    File,
    /// An i in a circle: Settings › About.
    Info,
    /// A capital T: words of one's own (the editor's Add Text).
    Letter,
    /// A square and a circle: a shape (the editor's Add Shape).
    Shapes,
    /// A box with two lines of words in it: a template's box for words.
    WordsBox,
    /// The kinds of a service list's rows, each drawn on a 16 by 16 grid with lines 1.4 wide and
    /// round ends: a rounded screen with a filled play mark (a video).
    KindVideo,
    /// The same screen with a sun and hills: a picture.
    KindPicture,
    /// Two arrows going round: a media playlist.
    KindPlaylist,
    /// An open book: a Bible passage.
    KindPassage,
    /// A dashed rounded square with a plus: an empty place.
    KindPlace,
}

/// Every icon, so a test can draw them all.
#[cfg(test)]
pub const ALL: [Icon; 79] = [
    Icon::Search,
    Icon::Theme,
    Icon::Play,
    Icon::Pause,
    Icon::Pencil,
    Icon::Reflow,
    Icon::Book,
    Icon::More,
    Icon::Picture,
    Icon::Look,
    Icon::Live,
    Icon::Status,
    Icon::Plus,
    Icon::ChevronUp,
    Icon::ChevronDown,
    Icon::ChevronLeft,
    Icon::ChevronRight,
    Icon::Gear,
    Icon::Sliders,
    Icon::Document,
    Icon::Library,
    Icon::Note,
    Icon::Message,
    Icon::Layers,
    Icon::Megaphone,
    Icon::Slide,
    Icon::Camera,
    Icon::Close,
    Icon::Back,
    Icon::Undo,
    Icon::Redo,
    Icon::ToEnd,
    Icon::Flag,
    Icon::Stage,
    Icon::Clock,
    Icon::SlideShow,
    Icon::Notes,
    Icon::Arrangement,
    Icon::Timeline,
    Icon::Target,
    Icon::Transition,
    Icon::Cut,
    Icon::Dissolve,
    Icon::Grid,
    Icon::Rows,
    Icon::Options,
    Icon::Sidebar,
    Icon::Trash,
    Icon::Loop,
    Icon::Sound,
    Icon::Muted,
    Icon::Check,
    Icon::Import,
    Icon::ImportFolder,
    Icon::SongbookDownload,
    Icon::Playlist,
    Icon::Table,
    Icon::Film,
    Icon::Stack,
    Icon::Notices,
    Icon::Display,
    Icon::Phone,
    Icon::Dots,
    Icon::Globe,
    Icon::Link,
    Icon::Sparkle,
    Icon::PhoneWave,
    Icon::Keyboard,
    Icon::Prompt,
    Icon::File,
    Icon::Info,
    Icon::Letter,
    Icon::Shapes,
    Icon::WordsBox,
    Icon::KindVideo,
    Icon::KindPicture,
    Icon::KindPlaylist,
    Icon::KindPassage,
    Icon::KindPlace,
];

/// The side of the grid the kinds' pictures are drawn on ([`Icon::KindVideo`] and the rest), and
/// how wide their lines are on it.
const KIND_GRID: f32 = 16.0;
const KIND_LINE: f32 = 1.4;

/// Draws inside a square using coordinates from 0 to 1.
/// How big the small picture of a shape is beside its name: wider than tall, as a new shape is.
pub const SHAPE_PICTURE: egui::Vec2 = egui::vec2(18.0, 13.0);

/// A small picture of one of the editor's shapes, filling `rect`: its outline, from the same
/// points the slide's shape is drawn from, so each looks like what it adds. The rounded
/// rectangle's corners are rounder than a new one's, so they still show at this size.
pub fn paint_shape(painter: &Painter, shape: sp_model::Shape, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.3, color);
    // Inside the cell by half the line, so the line itself stays within it.
    let rect = rect.shrink(0.65);
    match shape.corners() {
        Some(points) if shape != sp_model::Shape::Rectangle => {
            let points = points
                .into_iter()
                .map(|(x, y)| pos2(rect.min.x + x as f32 * rect.width(), rect.min.y + y as f32 * rect.height()))
                .collect();
            painter.add(Shape::closed_line(points, stroke));
        }
        Some(_) => {
            painter.rect_stroke(rect, 0.0, stroke, StrokeKind::Middle);
        }
        None if shape == sp_model::Shape::Ellipse => {
            painter.add(egui::epaint::EllipseShape::stroke(rect.center(), rect.size() / 2.0, stroke));
        }
        None => {
            painter.rect_stroke(rect, rect.height() * 0.36, stroke, StrokeKind::Middle);
        }
    }
}

/// The picture of `shape` ([`paint_shape`]) as a part of a button or a list's row, before its
/// name, in the colour the name is drawn in.
pub fn shape_atom<'a>(shape: sp_model::Shape) -> egui::Atom<'a> {
    egui::Atom::paint(SHAPE_PICTURE, move |ui, cell| {
        paint_shape(ui.painter(), shape, cell.rect, cell.fallback_text_color);
    })
}

struct Pen<'a> {
    painter: &'a Painter,
    square: Rect,
    stroke: Stroke,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        pos2(self.square.min.x + x * self.square.width(), self.square.min.y + y * self.square.height())
    }

    fn len(&self, v: f32) -> f32 {
        v * self.square.width()
    }

    fn line(&self, points: &[(f32, f32)]) {
        let points: Vec<Pos2> = points.iter().map(|(x, y)| self.at(*x, *y)).collect();
        self.painter.add(Shape::line(points, self.stroke));
    }

    fn closed(&self, points: &[(f32, f32)]) {
        let points: Vec<Pos2> = points.iter().map(|(x, y)| self.at(*x, *y)).collect();
        self.painter.add(Shape::closed_line(points, self.stroke));
    }

    fn filled(&self, points: &[(f32, f32)]) {
        let points: Vec<Pos2> = points.iter().map(|(x, y)| self.at(*x, *y)).collect();
        self.painter.add(Shape::convex_polygon(points, self.stroke.color, Stroke::NONE));
    }

    fn circle(&self, x: f32, y: f32, r: f32) {
        self.painter.circle_stroke(self.at(x, y), self.len(r), self.stroke);
    }

    fn dot(&self, x: f32, y: f32, r: f32) {
        self.painter.circle_filled(self.at(x, y), self.len(r), self.stroke.color);
    }

    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32, radius: f32) {
        let rect = Rect::from_min_max(self.at(x0, y0), self.at(x1, y1));
        self.painter.rect_stroke(rect, self.len(radius), self.stroke, StrokeKind::Middle);
    }

    /// A line with round ends through `points`, given on the kinds' grid.
    fn round(&self, points: &[(f32, f32)]) {
        let points: Vec<Pos2> = points.iter().map(|(x, y)| self.at(x / KIND_GRID, y / KIND_GRID)).collect();
        for end in [points.first(), points.last()].into_iter().flatten() {
            self.painter.circle_filled(*end, self.stroke.width / 2.0, self.stroke.color);
        }
        self.painter.add(Shape::line(points, self.stroke));
    }

    /// The outline of a rectangle with round corners, given on the kinds' grid: its points in
    /// order, the first again at the end.
    fn rounded(&self, x0: f32, y0: f32, x1: f32, y1: f32, radius: f32) -> Vec<(f32, f32)> {
        let corners = [
            (x1 - radius, y0 + radius, 0.75),
            (x1 - radius, y1 - radius, 0.0),
            (x0 + radius, y1 - radius, 0.25),
            (x0 + radius, y0 + radius, 0.5),
        ];
        let mut points: Vec<(f32, f32)> =
            corners.iter().flat_map(|(x, y, from)| quarter(*x, *y, radius, *from)).collect();
        points.extend(points.first().copied());
        points
    }

    fn fill_rect(&self, x0: f32, y0: f32, x1: f32, y1: f32, radius: f32) {
        let rect = Rect::from_min_max(self.at(x0, y0), self.at(x1, y1));
        self.painter.rect_filled(rect, self.len(radius), self.stroke.color);
    }

    /// Part of a circle, from one angle to another in turns (0 is right, 0.25 is down).
    fn arc(&self, x: f32, y: f32, r: f32, from: f32, to: f32) {
        let steps = 16;
        let points: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let angle = (from + (to - from) * i as f32 / steps as f32) * std::f32::consts::TAU;
                self.at(x + r * angle.cos(), y + r * angle.sin())
            })
            .collect();
        self.painter.add(Shape::line(points, self.stroke));
    }
}

/// A quarter of a circle round (`x`, `y`), clockwise from the angle `from` in turns (0 is right,
/// 0.25 is down), as points.
fn quarter(x: f32, y: f32, r: f32, from: f32) -> Vec<(f32, f32)> {
    let steps = 6;
    (0..=steps)
        .map(|i| {
            let angle = (from + 0.25 * i as f32 / steps as f32) * std::f32::consts::TAU;
            (x + r * angle.cos(), y + r * angle.sin())
        })
        .collect()
}

/// A curve from `from` to `to` bent by the two points between them (a cubic Bézier), as points
/// after `from`.
fn curve(from: (f32, f32), one: (f32, f32), two: (f32, f32), to: (f32, f32)) -> Vec<(f32, f32)> {
    let steps = 8;
    (1..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let u = 1.0 - t;
            let along = |a: f32, b: f32, c: f32, d: f32| {
                u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
            };
            (along(from.0, one.0, two.0, to.0), along(from.1, one.1, two.1, to.1))
        })
        .collect()
}

/// Draws an icon centred in `rect`, as large as fits, in one colour.
pub fn paint(painter: &Painter, icon: Icon, rect: Rect, color: Color32) {
    let side = rect.width().min(rect.height());
    let square = Rect::from_center_size(rect.center(), egui::vec2(side, side));
    let p = Pen { painter, square, stroke: Stroke::new((side / 11.0).clamp(1.0, 2.0), color) };
    match icon {
        Icon::Search => {
            p.circle(0.43, 0.43, 0.27);
            p.line(&[(0.63, 0.63), (0.88, 0.88)]);
        }
        // A circle split down the middle, with lines across its right half: one look, several
        // ways.
        Icon::Theme => {
            p.circle(0.5, 0.5, 0.346);
            p.line(&[(0.5, 0.154), (0.5, 0.846)]);
            p.line(&[(0.5, 0.346), (0.792, 0.346)]);
            p.line(&[(0.5, 0.5), (0.846, 0.5)]);
            p.line(&[(0.5, 0.654), (0.792, 0.654)]);
        }
        Icon::Play => p.filled(&[(0.28, 0.16), (0.84, 0.5), (0.28, 0.84)]),
        Icon::Pause => {
            p.fill_rect(0.24, 0.18, 0.42, 0.82, 0.03);
            p.fill_rect(0.58, 0.18, 0.76, 0.82, 0.03);
        }
        Icon::Pencil => {
            p.closed(&[(0.14, 0.86), (0.2, 0.64), (0.66, 0.18), (0.82, 0.34), (0.36, 0.8)]);
            p.line(&[(0.56, 0.28), (0.72, 0.44)]);
        }
        Icon::Reflow => {
            p.line(&[(0.14, 0.24), (0.86, 0.24)]);
            p.line(&[(0.14, 0.5), (0.62, 0.5)]);
            p.line(&[(0.14, 0.76), (0.86, 0.76)]);
            p.line(&[(0.74, 0.42), (0.86, 0.5), (0.74, 0.58)]);
        }
        Icon::Book => {
            p.line(&[(0.5, 0.26), (0.5, 0.84)]);
            p.line(&[(0.5, 0.26), (0.36, 0.18), (0.1, 0.18), (0.1, 0.76), (0.36, 0.76), (0.5, 0.84)]);
            p.line(&[(0.5, 0.26), (0.64, 0.18), (0.9, 0.18), (0.9, 0.76), (0.64, 0.76), (0.5, 0.84)]);
        }
        Icon::More => {
            for x in [0.2, 0.5, 0.8] {
                p.dot(x, 0.5, 0.075);
            }
        }
        Icon::Picture => {
            p.rect(0.1, 0.18, 0.9, 0.82, 0.08);
            p.dot(0.34, 0.38, 0.07);
            p.line(&[(0.14, 0.76), (0.4, 0.54), (0.56, 0.68), (0.7, 0.5), (0.88, 0.72)]);
        }
        Icon::Look => {
            p.circle(0.38, 0.5, 0.26);
            p.circle(0.62, 0.5, 0.26);
        }
        Icon::Live => {
            p.dot(0.5, 0.5, 0.1);
            p.arc(0.5, 0.5, 0.26, -0.12, 0.12);
            p.arc(0.5, 0.5, 0.26, 0.38, 0.62);
            p.arc(0.5, 0.5, 0.42, -0.1, 0.1);
            p.arc(0.5, 0.5, 0.42, 0.4, 0.6);
        }
        Icon::Status => {
            p.circle(0.5, 0.5, 0.38);
            p.dot(0.5, 0.31, 0.055);
            p.line(&[(0.5, 0.45), (0.5, 0.72)]);
        }
        Icon::Plus => {
            p.line(&[(0.5, 0.2), (0.5, 0.8)]);
            p.line(&[(0.2, 0.5), (0.8, 0.5)]);
        }
        Icon::ChevronUp => p.line(&[(0.24, 0.62), (0.5, 0.36), (0.76, 0.62)]),
        Icon::ChevronDown => p.line(&[(0.24, 0.38), (0.5, 0.64), (0.76, 0.38)]),
        Icon::ChevronLeft => p.line(&[(0.62, 0.24), (0.36, 0.5), (0.62, 0.76)]),
        Icon::ChevronRight => p.line(&[(0.38, 0.24), (0.64, 0.5), (0.38, 0.76)]),
        Icon::Gear => {
            p.circle(0.5, 0.5, 0.15);
            p.circle(0.5, 0.5, 0.3);
            for i in 0..8 {
                let a = i as f32 / 8.0 * std::f32::consts::TAU;
                p.line(&[(0.5 + 0.3 * a.cos(), 0.5 + 0.3 * a.sin()), (0.5 + 0.43 * a.cos(), 0.5 + 0.43 * a.sin())]);
            }
        }
        Icon::Sliders => {
            p.line(&[(0.14, 0.32), (0.86, 0.32)]);
            p.line(&[(0.14, 0.68), (0.86, 0.68)]);
            p.dot(0.64, 0.32, 0.1);
            p.dot(0.36, 0.68, 0.1);
        }
        Icon::Document => {
            p.rect(0.12, 0.2, 0.88, 0.8, 0.07);
            p.line(&[(0.26, 0.4), (0.74, 0.4)]);
            p.line(&[(0.26, 0.6), (0.6, 0.6)]);
        }
        Icon::Library => {
            p.rect(0.12, 0.34, 0.88, 0.86, 0.07);
            p.line(&[(0.2, 0.24), (0.8, 0.24)]);
            p.line(&[(0.28, 0.14), (0.72, 0.14)]);
        }
        Icon::Note => {
            p.dot(0.3, 0.74, 0.13);
            p.dot(0.72, 0.64, 0.13);
            p.line(&[(0.42, 0.74), (0.42, 0.22), (0.84, 0.14), (0.84, 0.64)]);
        }
        Icon::Message => {
            p.closed(&[(0.1, 0.46), (0.9, 0.12), (0.62, 0.9), (0.46, 0.58)]);
            p.line(&[(0.46, 0.58), (0.9, 0.12)]);
        }
        Icon::Layers => {
            p.closed(&[(0.5, 0.12), (0.9, 0.34), (0.5, 0.56), (0.1, 0.34)]);
            p.line(&[(0.1, 0.52), (0.5, 0.74), (0.9, 0.52)]);
            p.line(&[(0.1, 0.7), (0.5, 0.92), (0.9, 0.7)]);
        }
        Icon::Megaphone => {
            p.closed(&[(0.12, 0.4), (0.3, 0.4), (0.74, 0.16), (0.74, 0.84), (0.3, 0.6), (0.12, 0.6)]);
            p.line(&[(0.26, 0.62), (0.34, 0.88)]);
            p.arc(0.74, 0.5, 0.16, -0.18, 0.18);
        }
        Icon::Slide => {
            p.rect(0.1, 0.2, 0.9, 0.8, 0.07);
            p.line(&[(0.28, 0.42), (0.72, 0.42)]);
            p.line(&[(0.36, 0.6), (0.64, 0.6)]);
        }
        Icon::Camera => {
            p.rect(0.08, 0.26, 0.64, 0.74, 0.08);
            p.closed(&[(0.64, 0.44), (0.92, 0.28), (0.92, 0.72), (0.64, 0.56)]);
        }
        Icon::Close => {
            p.line(&[(0.24, 0.24), (0.76, 0.76)]);
            p.line(&[(0.76, 0.24), (0.24, 0.76)]);
        }
        // A circle turning back (anticlockwise), open at the upper left: from the top round the
        // right, the bottom and the left, with the head at the top pointing left.
        Icon::Back => {
            p.arc(0.5, 0.54, 0.32, -0.25, 0.56);
            p.line(&[(0.58, 0.09), (0.44, 0.22), (0.58, 0.35)]);
        }
        // An arrow back to the left, its tail turning down and under, as a step taken back.
        Icon::Undo => {
            p.line(&[(0.34, 0.22), (0.18, 0.38), (0.34, 0.54)]);
            p.line(&[(0.18, 0.38), (0.6, 0.38)]);
            p.arc(0.6, 0.58, 0.2, -0.25, 0.25);
            p.line(&[(0.6, 0.78), (0.36, 0.78)]);
        }
        // The same turned round: a step taken again.
        Icon::Redo => {
            p.line(&[(0.66, 0.22), (0.82, 0.38), (0.66, 0.54)]);
            p.line(&[(0.82, 0.38), (0.4, 0.38)]);
            p.arc(0.4, 0.58, 0.2, 0.75, 0.25);
            p.line(&[(0.4, 0.78), (0.64, 0.78)]);
        }
        Icon::ToEnd => {
            p.line(&[(0.12, 0.5), (0.7, 0.5)]);
            p.line(&[(0.5, 0.3), (0.7, 0.5), (0.5, 0.7)]);
            p.line(&[(0.86, 0.22), (0.86, 0.78)]);
        }
        Icon::Flag => {
            p.line(&[(0.24, 0.12), (0.24, 0.9)]);
            p.closed(&[(0.24, 0.16), (0.82, 0.16), (0.66, 0.36), (0.82, 0.56), (0.24, 0.56)]);
        }
        Icon::Stage => {
            p.rect(0.1, 0.16, 0.9, 0.66, 0.07);
            p.line(&[(0.5, 0.66), (0.5, 0.84)]);
            p.line(&[(0.3, 0.86), (0.7, 0.86)]);
        }
        Icon::Clock => {
            p.circle(0.5, 0.5, 0.38);
            p.line(&[(0.5, 0.26), (0.5, 0.5), (0.68, 0.6)]);
        }
        Icon::SlideShow => {
            p.rect(0.1, 0.2, 0.9, 0.8, 0.07);
            p.filled(&[(0.42, 0.36), (0.66, 0.5), (0.42, 0.64)]);
        }
        Icon::Notes => {
            p.rect(0.16, 0.12, 0.84, 0.88, 0.07);
            for y in [0.34, 0.5, 0.66] {
                p.line(&[(0.3, y), (0.7, y)]);
            }
        }
        Icon::Arrangement => {
            p.rect(0.08, 0.36, 0.34, 0.64, 0.05);
            p.rect(0.4, 0.36, 0.62, 0.64, 0.05);
            p.rect(0.68, 0.36, 0.92, 0.64, 0.05);
        }
        Icon::Timeline => {
            p.line(&[(0.08, 0.5), (0.92, 0.5)]);
            p.line(&[(0.26, 0.3), (0.26, 0.7)]);
            p.line(&[(0.52, 0.2), (0.52, 0.8)]);
            p.line(&[(0.76, 0.34), (0.76, 0.66)]);
        }
        Icon::Target => {
            p.circle(0.5, 0.5, 0.38);
            p.dot(0.5, 0.5, 0.13);
        }
        Icon::Transition => {
            p.rect(0.08, 0.18, 0.62, 0.66, 0.06);
            p.rect(0.38, 0.36, 0.92, 0.84, 0.06);
        }
        Icon::Cut => {
            p.fill_rect(0.14, 0.22, 0.44, 0.78, 0.04);
            p.fill_rect(0.56, 0.22, 0.86, 0.78, 0.04);
        }
        Icon::Dissolve => {
            p.rect(0.14, 0.18, 0.86, 0.82, 0.06);
            p.filled(&[(0.14, 0.82), (0.86, 0.18), (0.86, 0.82)]);
        }
        Icon::Grid => {
            for (x, y) in [(0.14, 0.14), (0.56, 0.14), (0.14, 0.56), (0.56, 0.56)] {
                p.fill_rect(x, y, x + 0.3, y + 0.3, 0.04);
            }
        }
        Icon::Rows => {
            for y in [0.24, 0.5, 0.76] {
                p.line(&[(0.14, y), (0.86, y)]);
            }
        }
        Icon::Options => {
            p.circle(0.5, 0.5, 0.38);
            for x in [0.32, 0.5, 0.68] {
                p.dot(x, 0.5, 0.05);
            }
        }
        Icon::Sidebar => {
            p.rect(0.1, 0.18, 0.9, 0.82, 0.07);
            p.line(&[(0.38, 0.18), (0.38, 0.82)]);
        }
        Icon::Trash => {
            p.line(&[(0.14, 0.24), (0.86, 0.24)]);
            p.line(&[(0.38, 0.24), (0.4, 0.12), (0.6, 0.12), (0.62, 0.24)]);
            p.closed(&[(0.22, 0.24), (0.28, 0.88), (0.72, 0.88), (0.78, 0.24)]);
            p.line(&[(0.42, 0.38), (0.43, 0.74)]);
            p.line(&[(0.58, 0.38), (0.57, 0.74)]);
        }
        Icon::Loop => {
            p.line(&[(0.16, 0.58), (0.16, 0.4), (0.28, 0.28), (0.8, 0.28)]);
            p.line(&[(0.68, 0.16), (0.8, 0.28), (0.68, 0.4)]);
            p.line(&[(0.84, 0.42), (0.84, 0.6), (0.72, 0.72), (0.2, 0.72)]);
            p.line(&[(0.32, 0.6), (0.2, 0.72), (0.32, 0.84)]);
        }
        Icon::Sound | Icon::Muted => {
            p.filled(&[(0.1, 0.38), (0.28, 0.38), (0.5, 0.18), (0.5, 0.82), (0.28, 0.62), (0.1, 0.62)]);
            if icon == Icon::Sound {
                p.arc(0.5, 0.5, 0.18, -0.12, 0.12);
                p.arc(0.5, 0.5, 0.33, -0.13, 0.13);
            } else {
                p.line(&[(0.64, 0.36), (0.9, 0.64)]);
                p.line(&[(0.9, 0.36), (0.64, 0.64)]);
            }
        }
        Icon::Check => p.line(&[(0.18, 0.54), (0.4, 0.76), (0.82, 0.26)]),
        Icon::Import => {
            p.line(&[(0.5, 0.12), (0.5, 0.62)]);
            p.line(&[(0.3, 0.44), (0.5, 0.64), (0.7, 0.44)]);
            p.line(&[(0.18, 0.84), (0.82, 0.84)]);
        }
        Icon::ImportFolder => {
            p.closed(&[(0.08, 0.22), (0.38, 0.22), (0.49, 0.35), (0.92, 0.35), (0.92, 0.84), (0.08, 0.84)]);
            p.line(&[(0.29, 0.59), (0.70, 0.59)]);
            p.line(&[(0.57, 0.46), (0.70, 0.59), (0.57, 0.72)]);
        }
        Icon::SongbookDownload => {
            p.closed(&[(0.18, 0.21), (0.29, 0.11), (0.84, 0.11), (0.84, 0.89), (0.29, 0.89), (0.18, 0.79)]);
            p.line(&[(0.18, 0.79), (0.29, 0.69), (0.84, 0.69)]);
            p.line(&[(0.53, 0.24), (0.53, 0.55)]);
            p.line(&[(0.38, 0.41), (0.53, 0.56), (0.68, 0.41)]);
        }
        Icon::Playlist => {
            for y in [0.24, 0.5, 0.76] {
                p.dot(0.16, y, 0.06);
                p.line(&[(0.34, y), (0.88, y)]);
            }
        }
        Icon::Table => {
            p.rect(0.12, 0.16, 0.88, 0.84, 0.08);
            p.line(&[(0.12, 0.4), (0.88, 0.4)]);
            p.line(&[(0.42, 0.4), (0.42, 0.84)]);
        }
        Icon::Film => {
            p.rect(0.1, 0.2, 0.9, 0.8, 0.08);
            p.filled(&[(0.42, 0.36), (0.66, 0.5), (0.42, 0.64)]);
        }
        Icon::KindVideo | Icon::KindPicture | Icon::KindPlaylist | Icon::KindPassage | Icon::KindPlace => {
            let k = Pen { painter, square, stroke: Stroke::new(side * KIND_LINE / KIND_GRID, color) };
            match icon {
                Icon::KindVideo | Icon::KindPicture => {
                    k.round(&k.rounded(1.75, 3.25, 14.25, 12.75, 2.2));
                    if icon == Icon::KindVideo {
                        // The play mark, filled, with a line 1 wide round it.
                        let mark =
                            [(6.7, 5.9), (6.7, 10.1), (10.2, 8.0)].map(|(x, y)| k.at(x / KIND_GRID, y / KIND_GRID));
                        let edge = Stroke::new(side / KIND_GRID, color);
                        painter.add(Shape::convex_polygon(mark.to_vec(), color, edge));
                    } else {
                        k.circle(5.3 / KIND_GRID, 6.4 / KIND_GRID, 1.0 / KIND_GRID);
                        k.round(&[(2.3, 11.4), (5.5, 8.6), (7.6, 10.4), (10.1, 7.7), (13.6, 11.2)]);
                    }
                }
                Icon::KindPlaylist => {
                    let mut over = vec![(2.6, 7.4)];
                    over.extend(quarter(5.1, 6.5, 2.5, 0.5));
                    over.push((12.4, 4.0));
                    k.round(&over);
                    k.round(&[(10.6, 2.2), (12.5, 4.0), (10.6, 5.8)]);
                    let mut under = vec![(13.4, 8.6)];
                    under.extend(quarter(10.9, 9.5, 2.5, 0.0));
                    under.push((3.6, 12.0));
                    k.round(&under);
                    k.round(&[(5.4, 13.8), (3.5, 12.0), (5.4, 10.2)]);
                }
                Icon::KindPassage => {
                    let mut pages = vec![(8.0, 4.4)];
                    pages.extend(curve((8.0, 4.4), (6.6, 3.4), (4.4, 3.1), (2.0, 3.5)));
                    pages.push((2.0, 11.8));
                    pages.extend(curve((2.0, 11.8), (4.4, 11.4), (6.6, 11.7), (8.0, 12.7)));
                    pages.extend(curve((8.0, 12.7), (9.4, 11.7), (11.6, 11.4), (14.0, 11.8)));
                    pages.push((14.0, 3.5));
                    pages.extend(curve((14.0, 3.5), (11.6, 3.1), (9.4, 3.4), (8.0, 4.4)));
                    k.round(&pages);
                    k.round(&[(8.0, 4.4), (8.0, 12.7)]);
                }
                _ => {
                    let edge: Vec<Pos2> = k
                        .rounded(2.5, 2.5, 13.5, 13.5, 2.4)
                        .iter()
                        .map(|(x, y)| k.at(x / KIND_GRID, y / KIND_GRID))
                        .collect();
                    let unit = side / KIND_GRID;
                    // Each dash has round ends, as every line of these pictures has.
                    for dash in Shape::dashed_line(&edge, k.stroke, 2.1 * unit, 2.3 * unit) {
                        if let Shape::LineSegment { points, .. } = &dash {
                            for end in points {
                                painter.circle_filled(*end, k.stroke.width / 2.0, color);
                            }
                        }
                        painter.add(dash);
                    }
                    k.round(&[(8.0, 5.9), (8.0, 10.1)]);
                    k.round(&[(5.9, 8.0), (10.1, 8.0)]);
                }
            }
        }
        Icon::Stack => {
            p.rect(0.1, 0.34, 0.74, 0.86, 0.06);
            p.line(&[(0.26, 0.24), (0.84, 0.24), (0.84, 0.7)]);
            p.line(&[(0.4, 0.14), (0.92, 0.14), (0.92, 0.58)]);
        }
        Icon::Notices => {
            p.line(&[(0.2, 0.3), (0.8, 0.3)]);
            p.line(&[(0.2, 0.5), (0.8, 0.5)]);
            p.line(&[(0.2, 0.7), (0.6, 0.7)]);
        }
        // The Settings list's icons, drawn as the design draws them on a grid of 13.
        Icon::Display => {
            p.rect(0.115, 0.192, 0.885, 0.692, 0.01);
            p.line(&[(0.346, 0.885), (0.654, 0.885)]);
        }
        Icon::Phone => {
            p.rect(0.308, 0.115, 0.692, 0.885, 0.01);
            p.line(&[(0.462, 0.754), (0.538, 0.754)]);
        }
        Icon::Dots => {
            for x in [0.231, 0.5, 0.769] {
                p.dot(x, 0.5, 0.092);
            }
        }
        Icon::Globe => {
            p.circle(0.5, 0.5, 0.385);
            p.line(&[(0.115, 0.5), (0.885, 0.5)]);
            // The meridian: a lens from pole to pole, two curves of the design's.
            let curve = |t: f32, side: f32| {
                let u = 1.0 - t;
                let x = 0.5 + side * 0.154 * 3.0 * u * t;
                let y = 0.115 * u * u * u + 3.0 * 0.269 * u * u * t + 3.0 * 0.731 * u * t * t + 0.885 * t * t * t;
                (x, y)
            };
            let lens: Vec<(f32, f32)> = (0..=16)
                .map(|i| curve(i as f32 / 16.0, -1.0))
                .chain((0..=16).map(|i| curve(1.0 - i as f32 / 16.0, 1.0)))
                .collect();
            p.closed(&lens);
        }
        Icon::Link => {
            p.line(&[(0.385, 0.615), (0.615, 0.385)]);
            p.line(&[(0.323, 0.485), (0.231, 0.577)]);
            p.arc(0.338, 0.685, 0.152, 0.625, 0.125);
            p.line(&[(0.446, 0.792), (0.538, 0.7)]);
            p.line(&[(0.477, 0.308), (0.569, 0.215)]);
            p.arc(0.677, 0.323, 0.152, 0.625, 1.125);
            p.line(&[(0.785, 0.431), (0.692, 0.523)]);
        }
        Icon::Sparkle => p.closed(&[
            (0.5, 0.115),
            (0.592, 0.408),
            (0.885, 0.5),
            (0.592, 0.592),
            (0.5, 0.885),
            (0.408, 0.592),
            (0.115, 0.5),
            (0.408, 0.408),
        ]),
        Icon::PhoneWave => {
            p.rect(0.269, 0.115, 0.577, 0.885, 0.01);
            p.arc(0.559, 0.5, 0.231, -0.116, 0.116);
        }
        Icon::Keyboard => {
            p.rect(0.115, 0.269, 0.885, 0.731, 0.01);
            for x in [0.269, 0.5, 0.731] {
                p.dot(x, 0.423, 0.05);
            }
            p.line(&[(0.346, 0.577), (0.654, 0.577)]);
        }
        Icon::Prompt => {
            p.line(&[(0.154, 0.269), (0.385, 0.5), (0.154, 0.731)]);
            p.line(&[(0.5, 0.731), (0.846, 0.731)]);
        }
        Icon::File => {
            p.closed(&[(0.231, 0.115), (0.577, 0.115), (0.769, 0.308), (0.769, 0.885), (0.231, 0.885)]);
            p.line(&[(0.577, 0.115), (0.577, 0.308), (0.769, 0.308)]);
        }
        Icon::Info => {
            p.circle(0.5, 0.5, 0.385);
            p.line(&[(0.5, 0.462), (0.5, 0.692)]);
            p.dot(0.5, 0.308, 0.05);
        }
        Icon::Letter => {
            p.line(&[(0.231, 0.231), (0.769, 0.231)]);
            p.line(&[(0.5, 0.231), (0.5, 0.808)]);
        }
        Icon::Shapes => {
            p.rect(0.138, 0.485, 0.523, 0.869, 0.01);
            p.circle(0.677, 0.323, 0.192);
        }
        Icon::WordsBox => {
            p.rect(0.138, 0.215, 0.862, 0.785, 0.01);
            p.line(&[(0.292, 0.408), (0.708, 0.408)]);
            p.line(&[(0.292, 0.585), (0.569, 0.585)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each shape's small picture is drawn inside its cell, no two alike; the plain rectangle's
    /// corners are sharp and the rounded one's are round enough to see at that size.
    #[test]
    fn every_shape_has_a_picture_of_its_own_inside_its_cell() {
        fn outline(shape: &Shape, into: &mut Vec<String>, bounds: &mut Rect) {
            match shape {
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| outline(shape, into, bounds)),
                Shape::Noop => {}
                other => {
                    *bounds = bounds.union(other.visual_bounding_rect());
                    into.push(match other {
                        Shape::Rect(rect) => format!("rect {:?}", rect.corner_radius),
                        Shape::Ellipse(ellipse) => format!("ellipse {:?}", ellipse.radius),
                        Shape::Path(path) => format!("path {:?}", path.points),
                        other => format!("{other:?}"),
                    });
                }
            }
        }
        let cell = Rect::from_min_size(pos2(40.0, 30.0), SHAPE_PICTURE);
        let mut pictures: Vec<(sp_model::Shape, Vec<String>)> = Vec::new();
        for shape in sp_model::Shape::ALL {
            let ctx = egui::Context::default();
            let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                paint_shape(ui.painter(), shape, cell, Color32::WHITE);
            });
            let (mut drawn, mut bounds) = (Vec::new(), Rect::NOTHING);
            output.shapes.iter().for_each(|clipped| outline(&clipped.shape, &mut drawn, &mut bounds));
            output.drop_without_applying_deltas();
            assert!(!drawn.is_empty(), "{shape:?} draws nothing");
            assert!(cell.expand(0.01).contains_rect(bounds), "{shape:?} leaves its cell: {bounds:?}");
            assert!(bounds.width() > cell.width() * 0.6 && bounds.height() > cell.height() * 0.6, "{shape:?}");
            assert!(pictures.iter().all(|(_, other)| *other != drawn), "{shape:?} looks like another");
            pictures.push((shape, drawn));
        }
        let of = |shape| pictures.iter().find(|(have, _)| *have == shape).map(|(_, drawn)| drawn[0].clone());
        assert_eq!(of(sp_model::Shape::Rectangle), Some(format!("rect {:?}", egui::CornerRadius::ZERO)));
        let rounded = of(sp_model::Shape::RoundedRect).expect("drawn");
        assert!(rounded.starts_with("rect ") && rounded != format!("rect {:?}", egui::CornerRadius::ZERO), "{rounded}");
    }

    /// Every icon can be drawn at small and large sizes, and in a square of no size at all.
    #[test]
    fn every_icon_draws_at_any_size() {
        let ctx = egui::Context::default();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            for icon in ALL {
                for side in [0.0, 9.0, 16.0, 64.0] {
                    let square = Rect::from_min_size(pos2(10.0, 10.0), egui::vec2(side, side));
                    paint(ui.painter(), icon, square, Color32::WHITE);
                }
            }
        });
        output.drop_without_applying_deltas();
    }

    #[test]
    fn the_list_of_all_icons_has_no_repeats() {
        for (i, a) in ALL.iter().enumerate() {
            assert!(!ALL[i + 1..].contains(a), "{a:?} is listed twice");
        }
    }
}
