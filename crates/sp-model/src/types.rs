use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::theme::{Shadow, SlideRect, TextStyle};

/// A colour with straight (not premultiplied) alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const BLACK: Rgba = Rgba::rgb(0, 0, 0);
    pub const WHITE: Rgba = Rgba::rgb(255, 255, 255);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Rgba {
        Rgba { r, g, b, a: 255 }
    }
}

/// The name a text box is addressed by. Themes style boxes by role.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Role(pub String);

impl Role {
    /// The line that says where a Bible verse is from.
    pub fn reference() -> Role {
        Role("reference".to_owned())
    }

    /// The role's name as people see it: "Main", "Translation", or the role's own name with
    /// a capital and spaces.
    pub fn label(&self) -> String {
        match self.0.as_str() {
            "primary" => "Main".to_owned(),
            "translation" => "Translation".to_owned(),
            other => {
                let spaced = other.replace('-', " ");
                let mut letters = spaced.chars();
                letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
            }
        }
    }

    /// The main language.
    pub fn primary() -> Role {
        Role("primary".to_owned())
    }

    /// The second language, shown with the main one.
    pub fn translation() -> Role {
        Role("translation".to_owned())
    }

    /// Where the translation of a Bible verse is from, when it is shown apart from the first.
    pub fn translation_reference() -> Role {
        Role("translation-reference".to_owned())
    }
}

/// What an object on a slide is. More kinds (pictures, video) are added here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", from = "ObjectKindIn")]
pub enum ObjectKind {
    /// A block of text. Line breaks in `text` are kept. `style` holds what this object sets
    /// for itself; the rest of its look comes from the theme. `spans` holds the words that
    /// look different from the rest, by character (see [`crate::TextSpan`]); they are kept
    /// sound, and move with the words when edited (see [`crate::edit_text`]) or decoded
    /// (see [`Presentation::decode_lyric_references`]).
    Text {
        text: String,
        #[serde(default, skip_serializing_if = "TextStyle::is_default")]
        style: TextStyle,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        spans: Vec<crate::TextSpan>,
        /// What single lines have over the box's look: one for each line, or none at all
        /// ([`crate::paragraphs`]). Read them with [`Object::paragraphs`]. A version from before them
        /// leaves them out, and shows every line as the box has it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        paragraphs: Vec<crate::ParagraphStyle>,
    },
    /// A drawn shape filling the object's place, in the object's fill colour.
    Shape {
        shape: Shape,
        /// How round a rounded rectangle's corners are: their radius as a share of the shape's
        /// shorter side, from 0 (sharp) to [`Shape::CORNER_MOST`] (ends fully round), so the
        /// shape looks the same at any size. `None` is the usual corner
        /// ([`Shape::CORNER_USUAL`]), which is all a file from before this says, and what a
        /// version from before it draws whatever is set. No other shape has it. Read it with
        /// [`ObjectKind::corner`] and set it with [`ObjectKind::set_corner`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        corner: Option<f32>,
    },
    /// A picture from a file, in the object's place. `file` is a name in the app's Images
    /// folder, or a whole path.
    Image {
        file: String,
        /// The source filename or the media bin's display name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file_name: Option<String>,
        #[serde(default)]
        fit: ImageFit,
        /// The shape the picture is cut to: none (its whole place), a circle (as wide as the
        /// place's shorter side, in its middle) or a rounded rectangle. None is written as
        /// nothing, so a file from before this, or one that sets none, reads and saves as it
        /// was; a version from before it draws the whole place. Read it with
        /// [`ObjectKind::image_mask`] and set it with [`ObjectKind::set_image_mask`].
        #[serde(default, skip_serializing_if = "ImageMask::is_none")]
        mask: ImageMask,
        /// How round a rounded mask's corners are: their radius as a share of the place's
        /// shorter side, as a rounded rectangle's (from 0 to [`Shape::CORNER_MOST`]). `None` is
        /// the usual corner ([`Shape::CORNER_USUAL`]). Only a rounded mask has one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        corner: Option<f32>,
        /// A video that plays once and stays on its last picture, where the others go round.
        #[serde(default, skip_serializing_if = "is_false")]
        plays_once: bool,
    },
    /// A live web page in the object's place, laid out at the object's size. `url` is an
    /// `https` address (the app opens nothing else).
    Web { url: String },
    /// A live NDI source in the object's place, received while the slide is on screen or being
    /// edited. `source` is the name NDI gives it (`COMPUTER (Source)`); empty until one is chosen.
    Ndi {
        #[serde(default)]
        source: String,
        /// How the picture sits in the box.
        #[serde(default)]
        scaling: ImageFit,
        /// The full stream, or the sender's lighter one.
        #[serde(default)]
        quality: NdiQuality,
        /// Whether the source's sound is wanted too. Kept as a setting; sound isn't played yet.
        #[serde(default, skip_serializing_if = "is_false")]
        sound: bool,
    },
    /// The screen of an iPhone, iPad or Mac that is showing it to this computer (Screen
    /// Mirroring), live, in the object's place: whoever is connected, while the slide is on screen
    /// or being edited. Empty while nobody is.
    Mirror {
        /// How the picture sits in the box.
        #[serde(default)]
        scaling: ImageFit,
        /// Whether the device's sound is heard while the box is on the audience's screens. A box
        /// from before there was any sound says nothing of it, and stays silent.
        #[serde(default, skip_serializing_if = "is_false")]
        sound: bool,
    },
    /// On a stage layout: what one of the audience screens shows, live, scaled into the
    /// object's place. Drawn only on a stage screen (anywhere else it shows nothing, or a
    /// stand-in in the operator's window).
    Screen {
        /// The screen, by its id, so renaming it changes nothing. `None` is the first audience
        /// screen, whichever that is; so is a screen that has gone, or is no longer an audience
        /// screen.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        screen: Option<Uuid>,
        /// How round its corners are, in slide units.
        #[serde(default, skip_serializing_if = "is_zero")]
        corner: f32,
        /// Words in a band across the top of the picture; none when empty.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        label: String,
    },
}

/// What a file holds for [`ObjectKind`]: the same shapes, read, then made sound (a file is not
/// to be trusted). A text object's spans are checked against its words here, so every way of
/// loading an object gets the same care.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum ObjectKindIn {
    Text {
        text: String,
        #[serde(default)]
        style: TextStyle,
        #[serde(default, deserialize_with = "crate::TextSpan::lenient")]
        spans: Vec<crate::TextSpan>,
        #[serde(default, deserialize_with = "crate::paragraphs::lenient")]
        paragraphs: Vec<crate::ParagraphStyle>,
    },
    Shape {
        shape: Shape,
        #[serde(default)]
        corner: Option<f32>,
    },
    Image {
        file: String,
        #[serde(default)]
        file_name: Option<String>,
        #[serde(default)]
        fit: ImageFit,
        #[serde(default, deserialize_with = "ImageMask::lenient")]
        mask: ImageMask,
        #[serde(default)]
        corner: Option<f32>,
        #[serde(default)]
        plays_once: bool,
    },
    Web {
        url: String,
    },
    Ndi {
        #[serde(default)]
        source: String,
        #[serde(default)]
        scaling: ImageFit,
        #[serde(default)]
        quality: NdiQuality,
        #[serde(default)]
        sound: bool,
    },
    Mirror {
        #[serde(default)]
        scaling: ImageFit,
        #[serde(default)]
        sound: bool,
    },
    Screen {
        #[serde(default)]
        screen: Option<Uuid>,
        #[serde(default)]
        corner: f32,
        #[serde(default)]
        label: String,
    },
}

impl From<ObjectKindIn> for ObjectKind {
    fn from(read: ObjectKindIn) -> ObjectKind {
        match read {
            ObjectKindIn::Text { text, style, spans, paragraphs } => {
                let spans =
                    if spans.is_empty() { spans } else { crate::TextSpan::normalize(spans, text.chars().count()) };
                let paragraphs = crate::paragraphs::normalize(paragraphs, &text);
                ObjectKind::Text { text, style, spans, paragraphs }
            }
            // Only a rounded rectangle has a corner of its own, a number within its range.
            ObjectKindIn::Shape { shape, corner } => ObjectKind::Shape {
                shape,
                corner: corner
                    .filter(|corner| shape == Shape::RoundedRect && corner.is_finite())
                    .map(|corner| corner.clamp(0.0, Shape::CORNER_MOST)),
            },
            // Only a rounded mask has a corner of its own, a number within its range.
            ObjectKindIn::Image { file, file_name, fit, mask, corner, plays_once } => ObjectKind::Image {
                file,
                file_name,
                fit,
                mask,
                corner: corner
                    .filter(|corner| mask == ImageMask::Rounded && corner.is_finite())
                    .map(|corner| corner.clamp(0.0, Shape::CORNER_MOST)),
                plays_once,
            },
            ObjectKindIn::Web { url } => ObjectKind::Web { url },
            ObjectKindIn::Ndi { source, scaling, quality, sound } => {
                ObjectKind::Ndi { source, scaling, quality, sound }
            }
            ObjectKindIn::Mirror { scaling, sound } => ObjectKind::Mirror { scaling, sound },
            ObjectKindIn::Screen { screen, corner, label } => ObjectKind::Screen { screen, corner, label },
        }
    }
}

impl ObjectKind {
    /// A picture (or video) from a file, fitted as asked, showing whole in its place (no mask).
    pub fn image(file: String, file_name: Option<String>, fit: ImageFit) -> ObjectKind {
        ObjectKind::Image { file, file_name, fit, mask: ImageMask::None, corner: None, plays_once: false }
    }

    /// How round a rectangle's corners are, as a share of its shorter side (see the `corner` of
    /// [`ObjectKind::Shape`]): 0 for a plain rectangle, the usual corner for a rounded one that
    /// sets none. `None` for every other shape and kind, which have no corner to set.
    pub fn corner(&self) -> Option<f32> {
        match self {
            ObjectKind::Shape { shape: Shape::Rectangle, .. } => Some(0.0),
            ObjectKind::Shape { shape: Shape::RoundedRect, corner } => {
                Some(corner.map_or(Shape::CORNER_USUAL, |corner| corner.clamp(0.0, Shape::CORNER_MOST)))
            }
            _ => None,
        }
    }

    /// Sets how round a rectangle's corners are (a share of its shorter side, kept within 0 to
    /// [`Shape::CORNER_MOST`]). Sharp is the plain rectangle and anything rounder the rounded
    /// one, so a version from before corners could be set draws a sharp one sharp and a rounded
    /// one with its usual corner. Nothing changes for another shape or kind.
    pub fn set_corner(&mut self, share: f32) {
        let ObjectKind::Shape { shape, corner } = self else { return };
        if !shape.is_rectangle() || !share.is_finite() {
            return;
        }
        let share = share.clamp(0.0, Shape::CORNER_MOST);
        (*shape, *corner) = if share > 0.0 { (Shape::RoundedRect, Some(share)) } else { (Shape::Rectangle, None) };
    }

    /// The shape a picture is cut to, with how round a rounded one's corners are (a share of the
    /// place's shorter side, the usual corner when it sets none; 0 for the others). `None` for
    /// every other kind.
    pub fn image_mask(&self) -> Option<(ImageMask, f32)> {
        match self {
            ObjectKind::Image { mask: ImageMask::Rounded, corner, .. } => Some((
                ImageMask::Rounded,
                corner.map_or(Shape::CORNER_USUAL, |corner| corner.clamp(0.0, Shape::CORNER_MOST)),
            )),
            ObjectKind::Image { mask, .. } => Some((*mask, 0.0)),
            _ => None,
        }
    }

    /// Cuts a picture to a shape. A rounded one keeps `corner` (kept within 0 to
    /// [`Shape::CORNER_MOST`]; `None`, or what isn't a number, is the usual corner); the
    /// others keep none. Nothing changes for another kind.
    pub fn set_image_mask(&mut self, to: ImageMask, share: Option<f32>) {
        let ObjectKind::Image { mask, corner, .. } = self else { return };
        *mask = to;
        *corner = share
            .filter(|share| to == ImageMask::Rounded && share.is_finite())
            .map(|share| share.clamp(0.0, Shape::CORNER_MOST));
    }

    /// Makes a shape another shape. A rounded rectangle chosen so starts with its usual corner;
    /// one that already is keeps the corner it has.
    pub fn set_shape(&mut self, to: Shape) {
        let ObjectKind::Shape { shape, corner } = self else { return };
        if *shape != to {
            (*shape, *corner) = (to, None);
        }
    }
}

/// How an item on a stage layout shows what it shows, as layouts kept it before an item had a
/// link with its settings (the clock, a timer, the notes, the next words) and as dev.33 reads
/// them. Read, an item that has a link's twin takes these into its link and keeps none of them;
/// saved, its link's settings are written here too, so dev.33 shows the item as it was set.
/// The words now, which no link shows, keep their choice of words here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageShows {
    /// The timer a timer item shows, by its id, running or not. `None` shows the first timer
    /// that is running, and nothing while none is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timer: Option<Uuid>,
    /// Which parts of the timer's time a timer item shows (written for the dev.34 test builds).
    /// Automatic is written as nothing, so a layout saved with it reads as before anywhere.
    #[serde(default, skip_serializing_if = "is_automatic")]
    pub timer_format: crate::TimerFormat,
    /// The older clock's hour cycle, also written for dev.33 when a stage layout is saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hours_24: Option<bool>,
    /// The older clock's seconds setting, also written for dev.33 when a stage layout is saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<bool>,
    /// How many lines of the slide's notes show, from the top; 0 shows them all.
    #[serde(default, skip_serializing_if = "is_zero_lines")]
    pub lines: u8,
    /// Which words of a song's slide the words now and the next words show.
    #[serde(default, skip_serializing_if = "StageWords::is_all")]
    pub songs: StageWords,
    /// Which words of a Bible passage's slide they show.
    #[serde(default, skip_serializing_if = "StageWords::is_all")]
    pub bible: StageWords,
}

impl StageShows {
    pub fn is_default(&self) -> bool {
        *self == StageShows::default()
    }
}

/// Which of a slide's words a box showing them (the stage's words now, a box showing the next
/// slide) shows, by the words' role: the main words, which a Bible passage's reference goes with (and words
/// with no role, which the main box takes), or the translation, with its reference. Words in a
/// box of a theme's own (a third Bible's, say) are neither, and show only with every language.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageWords {
    /// Every language on the slide: a song's main words and translation, every translation of a
    /// passage.
    #[default]
    All,
    /// The main words alone.
    Main,
    /// The translation alone.
    Translation,
}

impl StageWords {
    pub fn is_all(&self) -> bool {
        *self == StageWords::All
    }
}

fn is_automatic(format: &crate::TimerFormat) -> bool {
    *format == crate::TimerFormat::Automatic
}

fn is_zero_lines(value: &u8) -> bool {
    *value == 0
}

/// How a screen of another shape than the slides (16:9) shows them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Placing {
    /// All of the slide shows, as large as fits, in the middle; the rest of the screen is its
    /// own colour.
    #[default]
    Whole,
    /// The slide fills the screen, keeping its shape; what hangs over is cut off, and this is
    /// the part that is kept.
    Fill(Keep),
}

impl Placing {
    pub fn is_whole(&self) -> bool {
        *self == Placing::Whole
    }
}

/// Which part of the slide a screen that is filled keeps: along the height of a screen wider
/// than the slide, along the width of a taller one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Keep {
    /// The top, or the left.
    Start,
    #[default]
    Middle,
    /// The bottom, or the right.
    End,
}

impl Keep {
    pub const ALL: [Keep; 3] = [Keep::Start, Keep::Middle, Keep::End];

    /// How much of what is cut off comes off the start (the top, or the left).
    pub fn share(self) -> f64 {
        match self {
            Keep::Start => 0.0,
            Keep::Middle => 0.5,
            Keep::End => 1.0,
        }
    }
}

/// How a picture sits in its object's place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFit {
    /// All of the picture shows, as large as fits, keeping its shape.
    #[default]
    Fit,
    /// The place is filled, keeping the picture's shape; what hangs over is cut off.
    Fill,
    /// The picture is stretched to the place's shape.
    Stretch,
}

impl ImageFit {
    pub const ALL: [ImageFit; 3] = [ImageFit::Fit, ImageFit::Fill, ImageFit::Stretch];

    pub fn name(self) -> &'static str {
        match self {
            ImageFit::Fit => "Fit",
            ImageFit::Fill => "Fill",
            ImageFit::Stretch => "Stretch",
        }
    }
}

/// The shape a picture is cut to in its place (see the `mask` of [`ObjectKind::Image`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageMask {
    /// The whole place.
    #[default]
    None,
    /// A circle as wide as the place's shorter side, in its middle: a person's photo, round.
    Circle,
    /// The place with its corners rounded, as a rounded rectangle's.
    Rounded,
}

impl ImageMask {
    pub const ALL: [ImageMask; 3] = [ImageMask::None, ImageMask::Circle, ImageMask::Rounded];

    pub fn is_none(&self) -> bool {
        *self == ImageMask::None
    }

    /// Reads a mask from a file, where one this version doesn't know (from a newer one) or
    /// anything that isn't a mask is none: the picture shows whole, and the rest of the slide
    /// still opens.
    fn lenient<'de, D: serde::Deserializer<'de>>(from: D) -> Result<ImageMask, D::Error> {
        let raw = serde_json::Value::deserialize(from)?;
        Ok(serde_json::from_value(raw).unwrap_or_default())
    }
}

/// Which of an NDI source's streams a slide receives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NdiQuality {
    /// The full picture.
    #[default]
    Full,
    /// The sender's smaller picture: less of the network and of this computer.
    Light,
}

impl NdiQuality {
    pub const ALL: [NdiQuality; 2] = [NdiQuality::Full, NdiQuality::Light];

    pub fn name(self) -> &'static str {
        match self {
            NdiQuality::Full => "Full",
            NdiQuality::Light => "Light",
        }
    }
}

/// The name of an NDI source without its computer's: `Camera 1` of `STREAM-PC (Camera 1)`. A name
/// not in that shape is its own. A capture input's ([`capture_source`]) is its device's name, and
/// the AirPlay input's is "AirPlay".
pub fn ndi_short_name(source: &str) -> &str {
    match input_kind(source) {
        InputKind::Device(input) => input.name,
        InputKind::AirPlay => "AirPlay",
        InputKind::Network => ndi_parts(source).map_or(source, |(_, short)| short),
    }
}

/// The computer of an NDI source's name: `STREAM-PC` of `STREAM-PC (Camera 1)`. A capture
/// input has none (it is on this computer), nor has AirPlay.
pub fn ndi_computer(source: &str) -> Option<&str> {
    match input_kind(source) {
        InputKind::Device(_) | InputKind::AirPlay => None,
        InputKind::Network => ndi_parts(source).map(|(computer, _)| computer),
    }
}

/// What the source of a capture input (a camera or a capture card on this computer) starts
/// with, and what its parts are apart by. It is no NDI source's name: NDI names hold no such
/// character.
const CAPTURE: &str = "\u{1}capture\u{1}";

/// A capture input, as its source says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptureInput<'a> {
    /// How its device is connected: `usb`, `card`, `builtin` or `other`.
    pub how: &'a str,
    /// Its device's name, as the system gives it: "USB Capture HDMI".
    pub name: &'a str,
    /// What the system knows its device by. A USB device's may change with the socket it is
    /// plugged into; its name then finds it.
    pub id: &'a str,
}

/// The source of a capture input: a video input's source is one string everywhere (a media
/// item's, the name its pictures are kept under), and this one says it is a device on this
/// computer, and which.
pub fn capture_source(how: &str, name: &str, id: &str) -> String {
    let clean = |part: &str| part.replace('\u{1}', " ");
    format!("{CAPTURE}{}\u{1}{}\u{1}{}", clean(how), clean(name), clean(id))
}

/// A source as a capture input, if it is one.
pub fn capture_input(source: &str) -> Option<CaptureInput<'_>> {
    let mut parts = source.strip_prefix(CAPTURE)?.splitn(3, '\u{1}');
    Some(CaptureInput { how: parts.next()?, name: parts.next()?, id: parts.next()? })
}

/// The source of the AirPlay input: the screen an iPhone, iPad or Mac shows through Screen
/// Mirroring. One device shows its screen at a time, so there is one, whoever's it is. (No NDI
/// source's name, as [`CAPTURE`] is none.)
pub const AIRPLAY_SOURCE: &str = "\u{1}mirror";

/// What a video input's source is. Matched whole wherever the kinds differ, so a kind added
/// is asked about in every such place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputKind<'a> {
    /// An NDI source on the network, by the name NDI gives it.
    Network,
    /// A camera or a capture card on this computer.
    Device(CaptureInput<'a>),
    /// An iPhone's, iPad's or Mac's screen ([`AIRPLAY_SOURCE`]).
    AirPlay,
}

/// What a source is.
pub fn input_kind(source: &str) -> InputKind<'_> {
    if source == AIRPLAY_SOURCE {
        return InputKind::AirPlay;
    }
    capture_input(source).map_or(InputKind::Network, InputKind::Device)
}

/// An NDI source's name as its computer's and its own: the source's is in the brackets that close
/// at the end, from the ` (` that opens them, so either may hold brackets of its own
/// (`MacBook Pro (2) (Camera 1)`, `STUDIO (#00 (A4062))`).
fn ndi_parts(source: &str) -> Option<(&str, &str)> {
    let inside = source.strip_suffix(')')?;
    let mut depth = 0usize;
    for (at, letter) in source.char_indices().rev() {
        match letter {
            ')' => depth += 1,
            '(' => {
                depth -= 1;
                if depth == 0 {
                    return source[..at].strip_suffix(' ').map(|computer| (computer, &inside[at + 1..]));
                }
            }
            _ => {}
        }
    }
    None
}

/// The shapes the editor can draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    RoundedRect,
    Rectangle,
    Ellipse,
    Triangle,
    RightTriangle,
    Rhombus,
    Polygon,
    Star,
    DoubleArrow,
    Arrow,
}

impl Shape {
    /// Every shape, in the order the editor offers them: the plain rectangle first.
    pub const ALL: [Shape; 10] = [
        Shape::Rectangle,
        Shape::RoundedRect,
        Shape::Ellipse,
        Shape::Triangle,
        Shape::RightTriangle,
        Shape::Rhombus,
        Shape::Polygon,
        Shape::Star,
        Shape::DoubleArrow,
        Shape::Arrow,
    ];

    /// The corner a rounded rectangle has when nothing is set: its radius as a share of the
    /// shape's shorter side.
    pub const CORNER_USUAL: f32 = 0.12;
    /// The roundest corner: half the shorter side, so the short ends are half circles.
    pub const CORNER_MOST: f32 = 0.5;

    /// Whether the shape is a rectangle, sharp or rounded: the two are one shape with a corner
    /// to set.
    pub fn is_rectangle(self) -> bool {
        matches!(self, Shape::Rectangle | Shape::RoundedRect)
    }

    pub fn name(self) -> &'static str {
        match self {
            Shape::RoundedRect => "Rounded Rect",
            Shape::Rectangle => "Rectangle",
            Shape::Ellipse => "Ellipse",
            Shape::Triangle => "Triangle",
            Shape::RightTriangle => "Right Triangle",
            Shape::Rhombus => "Rhombus",
            Shape::Polygon => "Polygon",
            Shape::Star => "Star",
            Shape::DoubleArrow => "Double Arrow",
            Shape::Arrow => "Arrow",
        }
    }

    /// The shape's outline as points in a box from (0, 0) to (1, 1), for the shapes made of
    /// straight lines. Rounded shapes are drawn as curves instead and give `None`.
    pub fn corners(self) -> Option<Vec<(f64, f64)>> {
        use std::f64::consts::PI;
        let ring = |count: usize, inner: Option<f64>| -> Vec<(f64, f64)> {
            let steps = if inner.is_some() { count * 2 } else { count };
            (0..steps)
                .map(|step| {
                    let radius = match inner {
                        Some(inner) if step % 2 == 1 => inner,
                        _ => 0.5,
                    };
                    let angle = -PI / 2.0 + 2.0 * PI * step as f64 / steps as f64;
                    (0.5 + radius * angle.cos(), 0.5 + radius * angle.sin())
                })
                .collect()
        };
        Some(match self {
            Shape::RoundedRect | Shape::Ellipse => return None,
            Shape::Rectangle => vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)],
            Shape::Triangle => vec![(0.5, 0.0), (1.0, 1.0), (0.0, 1.0)],
            Shape::RightTriangle => vec![(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)],
            Shape::Rhombus => vec![(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)],
            Shape::Polygon => ring(5, None),
            Shape::Star => ring(5, Some(0.2)),
            Shape::Arrow => vec![(0.0, 0.3), (0.6, 0.3), (0.6, 0.0), (1.0, 0.5), (0.6, 1.0), (0.6, 0.7), (0.0, 0.7)],
            Shape::DoubleArrow => vec![
                (0.0, 0.5),
                (0.3, 0.0),
                (0.3, 0.3),
                (0.7, 0.3),
                (0.7, 0.0),
                (1.0, 0.5),
                (0.7, 1.0),
                (0.7, 0.7),
                (0.3, 0.7),
                (0.3, 1.0),
            ],
        })
    }
}

/// A line drawn round an object's box or shape.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct StrokeLook {
    /// In slide units.
    pub width: f32,
    pub color: Rgba,
}

fn full_opacity() -> f32 {
    1.0
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero(value: &f32) -> bool {
    *value == 0.0
}

fn is_full(value: &f32) -> bool {
    *value == 1.0
}

/// The edge an object is cut at. Only while it is where it was then: once somebody moves or sizes it, all of
/// it shows, wherever that is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cut {
    pub edge: SlideRect,
    pub placed: SlideRect,
}

/// One thing on a slide. A slide's objects are drawn in order, the first at the bottom.
///
/// The theme decides where an object goes and how it looks unless the object says otherwise:
/// each field here that is `None` means "as the theme has it".
///
/// In a file, the fill of one with an outline is written with the outline (see its [`Serialize`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(remote = "Self")]
pub struct Object {
    pub id: Uuid,
    /// The name shown in the editor's object list.
    pub name: String,
    /// Which theme style the object follows, and how other parts of the app find it (the main
    /// language, the translation). `None` for an object that belongs to no role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
    /// Where the object sits, in slide units. `None` uses the theme's place for its role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<SlideRect>,
    /// Turned clockwise about its centre, in degrees.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rotation: f32,
    /// From 0 (invisible) to 1 (solid).
    #[serde(default = "full_opacity", skip_serializing_if = "is_full")]
    pub opacity: f32,
    /// A hidden object is kept on the slide but not drawn.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// A locked object cannot be selected or moved by clicking on the slide.
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
    /// The colour the object's box is filled with behind its content. A text box with no
    /// own fill takes its template box's background, if there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Rgba>,
    /// The fill running from its colour to another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<crate::Gradient>,
    /// A line round the object's box or shape. `None` draws none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<StrokeLook>,
    /// How that line is dashed, joined and coloured along, if not as usual. (Import only. One with an
    /// outline has it there: [`crate::Outline::look`].)
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::outline::lenient_look")]
    pub line_look: Option<Box<crate::LineLook>>,
    /// For a shape: the outline it has in place of its own (its `shape`), if it was given one. A
    /// version from before outlines leaves this unread and draws the `shape`, so that is the one
    /// most like it. For a picture: what it is cut to, in place of its `mask`; such a version
    /// shows the whole picture. An outline that can't be read is none, and the rest of the song
    /// opens.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::Outline::lenient")]
    pub outline: Option<crate::Outline>,
    /// For a text object: the lines its words are bent along or between, as shares of its box (its
    /// margins don't count). An odd number of paths: words run along each, smaller where they are too
    /// long for it. An even number: words fill the room between each path and the next, from left to right. A version
    /// that doesn't know them, and lines that can't be read, leave the words straight. (Import only.)
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::Outline::lenient")]
    pub words_along: Option<crate::Outline>,
    /// A shadow behind the object's box or shape. `None` draws none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<Shadow>,
    /// Mirrored left to right, and top to bottom, about its centre.
    #[serde(default, skip_serializing_if = "is_false")]
    pub flip_h: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub flip_v: bool,
    /// How the object comes onto its slide, if it has a build of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_in: Option<crate::Build>,
    /// How the object leaves its slide on a click, if it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_out: Option<crate::Build>,
    /// When it, or parts of it, come and leave, for an object from a presentation: it goes by these, and
    /// not by its builds.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "crate::build::lenient")]
    pub moments: Vec<crate::Moment>,
    /// What of the slide it shows within, for an object that reaches over the edge of the narrower or lower
    /// slide it came from. (Import only.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<Cut>,
    /// For a text object: what it shows instead of its words, if it is linked to something.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<crate::TextLink>,
    /// What live values change on it besides a text box's words: its picture, how much of a
    /// shape is drawn, whether it shows. Boxed, as few objects have any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_links: Option<Box<crate::ValueLinks>>,
    /// On a stage layout, for an item such as the clock or a timer: how it shows what it shows.
    #[serde(default, skip_serializing_if = "StageShows::is_default")]
    pub shows: StageShows,
    /// While a text object's paragraphs come one by one: how much of each shows, from 0 to 1. `None` is
    /// all of them. Worked out as the slide is drawn, never saved.
    #[serde(skip)]
    pub shown_paragraphs: Option<Vec<f32>>,
    /// Those of them on their way in or out: drawn each by itself, over the others. Never saved either.
    #[serde(skip)]
    pub moving_paragraphs: Vec<crate::MovingParagraph>,
    #[serde(flatten)]
    pub kind: ObjectKind,
}

/// The fill of an object with an outline is written beside the outline, not as the object's own: a
/// version from before outlines draws the object's whole box, and filled it could cover the slide's
/// words. There it has its line at the most.
impl Serialize for Object {
    fn serialize<S: serde::Serializer>(&self, into: S) -> Result<S::Ok, S::Error> {
        if self.outline.is_none() || (self.fill.is_none() && self.gradient.is_none()) {
            return Object::serialize(self, into);
        }
        let mut written = self.clone();
        let colour = (written.fill.take(), written.gradient.take());
        written.outline = written.outline.map(|outline| outline.written_with(colour));
        Object::serialize(&written, into)
    }
}

/// A fill of its own is the newer hand, one chosen in a version from before outlines, and counts
/// before the one beside its outline. An outline that can't be read has none to give.
impl<'de> Deserialize<'de> for Object {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Object, D::Error> {
        let mut object = Object::deserialize(from)?;
        if let Some(colour) = object.outline.as_mut().and_then(crate::Outline::take_colour)
            && object.fill.is_none()
            && object.gradient.is_none()
        {
            (object.fill, object.gradient) = colour;
        }
        Ok(object)
    }
}

impl Object {
    /// Draws the line round the object so.
    pub fn set_line_look(&mut self, look: crate::LineLook) {
        let look = look.sound();
        self.line_look = (look != crate::LineLook::default()).then(|| Box::new(look));
    }

    /// Gives the object this line, or none. One of a new colour is that colour all along.
    pub fn set_stroke(&mut self, stroke: Option<StrokeLook>) {
        if stroke.is_some_and(|new| self.stroke.is_none_or(|old| old.color != new.color)) {
            self.set_line_to_one_colour();
        }
        self.stroke = stroke;
    }

    /// Takes the gradient of its line away, which leaves the line's own colour. Its dashes and ends stay.
    pub fn set_line_to_one_colour(&mut self) {
        let plain = |look: &crate::LineLook| crate::LineLook { gradient: None, ..look.clone() };
        if let Some(look) = self.line_look.as_deref().filter(|look| look.gradient.is_some()).map(plain) {
            self.set_line_look(look);
        }
        let look = self.outline.as_ref().and_then(|outline| outline.look());
        if let Some(look) = look.filter(|look| look.gradient.is_some()).map(plain) {
            self.outline = self.outline.take().map(|outline| outline.with_look(look));
        }
    }

    pub fn is_clock(&self) -> bool {
        matches!(self.link, Some(crate::TextLink::Clock { .. })) && matches!(self.kind, ObjectKind::Text { .. })
    }

    /// Linked text: a text object showing what its link says (the time, a timer, the song's
    /// title…) instead of words typed in it. On a theme's layout it is one of the layout's
    /// objects, filled in for each slide drawn with it, never a box for a slide's words.
    pub fn is_linked_text(&self) -> bool {
        self.link.is_some() && matches!(self.kind, ObjectKind::Text { .. })
    }

    /// The part of the slide it shows within, if that isn't all of it.
    pub fn shown_within(&self) -> Option<SlideRect> {
        self.cut.filter(|cut| self.frame == Some(cut.placed)).map(|cut| cut.edge)
    }

    /// Puts it somewhere else with what it is cut to: for a move that is only shown, as an effect makes.
    pub(crate) fn carry_to(&mut self, frame: SlideRect) {
        if let Some(cut) = self.cut.as_mut().filter(|cut| self.frame == Some(cut.placed)) {
            cut.placed = frame;
        }
        self.frame = Some(frame);
    }

    /// A text object that follows the theme for its role.
    pub fn text(role: Role, text: impl Into<String>) -> Object {
        let name = role.label();
        Object {
            id: Uuid::new_v4(),
            name,
            role: Some(role),
            frame: None,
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
            shows: StageShows::default(),
            gradient: None,
            shown_paragraphs: None,
            moving_paragraphs: Vec::new(),
            kind: ObjectKind::Text {
                text: text.into(),
                style: TextStyle::default(),
                spans: Vec::new(),
                paragraphs: Vec::new(),
            },
        }
    }

    /// A shape in the middle of the slide, filled light blue as a new shape is.
    pub fn shape(shape: Shape) -> Object {
        Object {
            id: Uuid::new_v4(),
            name: shape.name().to_owned(),
            role: None,
            frame: Some(SlideRect { x: 660.0, y: 340.0, w: 600.0, h: 400.0 }),
            rotation: 0.0,
            opacity: 1.0,
            hidden: false,
            locked: false,
            fill: Some(Rgba::rgb(110, 170, 240)),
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
            shows: StageShows::default(),
            gradient: None,
            shown_paragraphs: None,
            moving_paragraphs: Vec::new(),
            kind: ObjectKind::Shape { shape, corner: None },
        }
    }

    /// A picture from a file, sized to the picture's shape and centred on the slide.
    pub fn image(file: String, name: String, width: u32, height: u32) -> Object {
        let aspect = width.max(1) as f32 / height.max(1) as f32;
        let (w, h) = if aspect >= 16.0 / 9.0 { (960.0, 960.0 / aspect) } else { (540.0 * aspect, 540.0) };
        Object {
            name,
            frame: Some(SlideRect { x: (crate::SLIDE_WIDTH - w) / 2.0, y: (crate::SLIDE_HEIGHT - h) / 2.0, w, h }),
            fill: None,
            kind: ObjectKind::image(file, None, ImageFit::Fit),
            ..Object::shape(Shape::Rectangle)
        }
    }

    /// A web page box over the whole slide (the owner, 26 November). With an empty address it
    /// shows nothing until one is typed.
    pub fn web(url: String) -> Object {
        Object {
            name: "Web page".to_owned(),
            frame: Some(crate::WHOLE_SLIDE),
            fill: None,
            kind: ObjectKind::Web { url },
            ..Object::shape(Shape::Rectangle)
        }
    }

    /// An NDI source box over the whole slide (the owner, 26 November). With no source chosen
    /// it shows an empty box until one is.
    pub fn ndi(source: String) -> Object {
        Object {
            name: "NDI source".to_owned(),
            frame: Some(crate::WHOLE_SLIDE),
            fill: None,
            kind: ObjectKind::Ndi { source, scaling: ImageFit::Fit, quality: NdiQuality::Full, sound: false },
            ..Object::shape(Shape::Rectangle)
        }
    }

    /// An AirPlay box: for the screen of an iPhone, iPad or Mac that is showing it to this
    /// computer, over the whole slide (the owner, 26 November). It is empty until one connects.
    /// (Boxes saved before the name AirPlay keep the name they were saved with.)
    pub fn mirror() -> Object {
        Object {
            name: "AirPlay".to_owned(),
            frame: Some(crate::WHOLE_SLIDE),
            fill: None,
            kind: ObjectKind::Mirror { scaling: ImageFit::Fit, sound: true },
            ..Object::shape(Shape::Rectangle)
        }
    }

    /// A picture of what an audience screen shows, for a stage layout: the first audience
    /// screen's, a third of the stage wide, in its top right corner.
    pub fn screen(screen: Option<Uuid>) -> Object {
        let (w, h) = (640.0, 360.0);
        Object {
            name: "Screen".to_owned(),
            frame: Some(SlideRect { x: crate::SLIDE_WIDTH - w - 40.0, y: 130.0, w, h }),
            fill: None,
            kind: ObjectKind::Screen { screen, corner: 0.0, label: String::new() },
            ..Object::shape(Shape::Rectangle)
        }
    }

    /// Makes a shape one of the editor's shapes, in place of an outline of its own if it has one
    /// (see [`ObjectKind::set_shape`]).
    pub fn set_shape(&mut self, to: Shape) {
        if matches!(self.kind, ObjectKind::Shape { .. }) {
            self.kind.set_shape(to);
            self.outline = None;
        }
    }

    /// How round a rectangle's corners are ([`ObjectKind::corner`]); a shape with an outline of its
    /// own has none to set.
    pub fn corner(&self) -> Option<f32> {
        if self.outline.is_some() { None } else { self.kind.corner() }
    }

    /// The object's own text settings, over its theme box.
    pub fn text_style(&self) -> Option<&crate::TextStyle> {
        match &self.kind {
            ObjectKind::Text { style, .. } => Some(style),
            ObjectKind::Shape { .. }
            | ObjectKind::Image { .. }
            | ObjectKind::Web { .. }
            | ObjectKind::Ndi { .. }
            | ObjectKind::Mirror { .. }
            | ObjectKind::Screen { .. } => None,
        }
    }

    /// Gives a text object another look altogether, as one pasted: its lines keep nothing of their own
    /// that a box's look says. Any other object is left as it is.
    pub fn wear(&mut self, look: crate::TextStyle) {
        if let ObjectKind::Text { style, paragraphs, .. } = &mut self.kind {
            let list = look.list.unwrap_or_default();
            crate::paragraphs::follow_box(paragraphs, crate::paragraphs::WholeBox::ALL, list);
            *style = look;
        }
    }

    /// The object's own text settings, to change; `None` for an object that is not text.
    pub fn text_style_mut(&mut self) -> Option<&mut crate::TextStyle> {
        match &mut self.kind {
            ObjectKind::Text { style, .. } => Some(style),
            ObjectKind::Shape { .. }
            | ObjectKind::Image { .. }
            | ObjectKind::Web { .. }
            | ObjectKind::Ndi { .. }
            | ObjectKind::Mirror { .. }
            | ObjectKind::Screen { .. } => None,
        }
    }

    /// The words of a text object that look different from the rest; none for other objects.
    pub fn spans(&self) -> &[crate::TextSpan] {
        match &self.kind {
            ObjectKind::Text { spans, .. } => spans,
            _ => &[],
        }
    }

    /// What a text object's single lines have over the box's look: one for each line, or none.
    pub fn paragraphs(&self) -> &[crate::ParagraphStyle] {
        match &self.kind {
            ObjectKind::Text { text, paragraphs, .. } => crate::paragraphs::sound(paragraphs, text),
            _ => &[],
        }
    }

    /// Replaces the characters from `start` to `end` of a text object's words with `with`,
    /// moving its spans to follow ([`crate::edit_text`]). Does nothing to other objects.
    pub fn replace_text(&mut self, start: usize, end: usize, with: &str) {
        let were = self.words_were();
        if let ObjectKind::Text { text, spans, paragraphs, .. } = &mut self.kind {
            crate::edit_text(text, spans, paragraphs, start, end, with);
        }
        self.moments_follow(were);
    }

    /// Makes the line the character `at` is on go on with the paragraph above it, in a box whose
    /// lines have looks of their own: no mark, no number, no room between. The first line has none
    /// above it.
    pub fn go_on_from_above(&mut self, at: usize) {
        let ObjectKind::Text { text, paragraphs, .. } = &mut self.kind else { return };
        let line = text.chars().take(at).filter(|c| *c == '\n').count();
        if line > 0 && !crate::paragraphs::sound(paragraphs, text).is_empty() {
            paragraphs[line].continued = true;
        }
    }

    /// Makes a text object's words `new`, by the smallest change that gets there (or, if it
    /// has as many characters as before, letter for letter), so the spans on the words that
    /// stay stay with them. Every writer of a text object's words that has
    /// the whole new text, not an edit, comes here. Does nothing to other objects.
    pub fn set_text(&mut self, new: &str) {
        let were = self.words_were();
        self.change_text(new);
        self.moments_follow(were);
    }

    fn change_text(&mut self, new: &str) {
        let ObjectKind::Text { text, spans, paragraphs, .. } = &mut self.kind else { return };
        // Lines keep their looks where there are as many as before, and are found again otherwise.
        let same_lines = paragraphs.is_empty() || text.matches('\n').count() == new.matches('\n').count();
        if spans.is_empty() && same_lines {
            if text != new {
                new.clone_into(text);
            }
        } else if same_lines && text.chars().count() == new.chars().count() {
            // Letters swapped for letters (capitals, a corrected word): each stays as styled as
            // it was.
            new.clone_into(text);
        } else if let Some((start, end, with)) = crate::smallest_edit(text, new) {
            let (start, end) =
                if with.is_empty() { crate::paragraphs::whole_lines(text, start, end) } else { (start, end) };
            crate::edit_text(text, spans, paragraphs, start, end, with);
        }
    }

    /// Whether this is part of a slide's background, for where a new picture goes
    /// ([`Slide::over_the_background`]): a picture or video, or a shape whose frame reaches all
    /// four edges of the slide, at or beyond each (as the design defines it, 27 November; its
    /// fill and opacity aren't looked at).
    pub fn is_background(&self) -> bool {
        match &self.kind {
            ObjectKind::Image { .. } => true,
            ObjectKind::Shape { .. } => self.frame.is_some_and(|frame| {
                frame.x <= 0.0
                    && frame.y <= 0.0
                    && frame.x + frame.w >= crate::SLIDE_WIDTH
                    && frame.y + frame.h >= crate::SLIDE_HEIGHT
            }),
            ObjectKind::Text { .. }
            | ObjectKind::Web { .. }
            | ObjectKind::Ndi { .. }
            | ObjectKind::Mirror { .. }
            | ObjectKind::Screen { .. } => false,
        }
    }

    /// True for a box that holds a song's words to sing: the main language's or the
    /// translation's, shown, with words in it. A deck's text boxes, a title, a clock or a caption
    /// in a box of another role (or of none) are not a song's words.
    pub fn holds_song_words(&self) -> bool {
        !self.hidden
            && self.role.as_ref().is_some_and(|role| matches!(role.0.as_str(), "primary" | "translation"))
            && self.as_text().is_some_and(|words| !words.trim().is_empty())
    }

    pub fn as_text(&self) -> Option<&str> {
        match &self.kind {
            ObjectKind::Text { text, .. } => Some(text),
            ObjectKind::Shape { .. }
            | ObjectKind::Image { .. }
            | ObjectKind::Web { .. }
            | ObjectKind::Ndi { .. }
            | ObjectKind::Mirror { .. }
            | ObjectKind::Screen { .. } => None,
        }
    }
}

impl Slide {
    /// Replaces the words of the main and translation text. The objects keep their ids, places
    /// and looks. An empty text removes that object; a missing one is added.
    pub fn set_words(&mut self, primary: &str, translation: &str) {
        // Main goes below the translation when it has to be added.
        for (position, role, text) in [(0, Role::primary(), primary), (usize::MAX, Role::translation(), translation)] {
            let text = crate::clean_box_text(text);
            let existing = self.objects.iter().position(|o| o.role.as_ref() == Some(&role));
            match (existing, text.is_empty()) {
                (Some(at), true) => {
                    self.objects.remove(at);
                }
                (Some(at), false) => {
                    // Only the words change; the object keeps the look it was given.
                    self.objects[at].set_text(&text);
                }
                (None, false) => {
                    let at = position.min(self.objects.len());
                    self.objects.insert(at, Object::text(role, text));
                }
                (None, true) => {}
            }
        }
    }
}

fn enabled_by_default() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slide {
    pub id: Uuid,
    /// Everything on the slide, bottom first.
    pub objects: Vec<Object>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    /// The theme template the slide is drawn with, by its id. `None` lets the theme choose
    /// the template that suits what is on the slide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<Uuid>,
    /// How the screens change to this slide; `None` uses the transition chosen for all slides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<crate::Transition>,
    /// What the slide does when it goes on screen, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<crate::ShowAction>,
    /// The macros the slide runs when it goes on screen, by their ids, after its own actions.
    /// A field of its own, never a kind of action: a build from before it reads a song file
    /// with a field it doesn't know (and so opens the song, without the macros), but refuses
    /// the whole file for a kind of action it doesn't know.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub macros: Vec<Uuid>,
    /// A letter or digit that puts this slide on screen in the Show view, before any group's
    /// letter. Kept in capitals.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hot_key: Option<char>,
    /// Goes on to the next slide by itself this many seconds after it is put on screen: at most
    /// [`Slide::LONGEST_ADVANCE`], also as read from a file.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "Slide::read_advance")]
    pub advance: Option<f32>,
    /// Why this slide, brought in from a presentation file, needs a look before it is used.
    /// Kept with the slide, so it survives a restart, until the person marks it as checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<String>,
    /// Everything that comes at a click, or by itself, is there from the start; what leaves still
    /// leaves at its click. Chosen for a whole presentation, and kept on each of its slides.
    #[serde(default, skip_serializing_if = "is_false")]
    pub all_at_once: bool,
    /// Its words are hidden (Hide the Words): the same slide, its words and all, marked so that
    /// they are not drawn. Everything that is worked out from the words stays as it is: its
    /// click builds and their steps, the size of a box fitted to its text, the template the
    /// theme picks for it. Pictures, shapes, videos and web pages, and each box's own fill,
    /// outline and shadow, are drawn as ever. Set on the copy the audience screens draw, never
    /// saved: the song itself is never changed.
    #[serde(skip)]
    pub words_hidden: bool,
    /// The end of a song's mark is drawn under its words, on a layer of its own, wherever the
    /// screen's theme puts and fits them: this is how far down the slide the mark may reach, in
    /// slide units. On a slide too full for it above that, the words make room (they move up
    /// in their box, or are fitted a little smaller), or else the mark is drawn smaller; only
    /// with no room even for its smallest is it left out. On a slide with room the words are
    /// laid out as ever. Set on the copy the audience screens draw, never saved.
    #[serde(skip)]
    pub end_mark: Option<f32>,
    /// The theme layout's objects that follow something, as this drawing shows them, drawn in
    /// place of the layout's own of the same id: its linked text (its clocks, a box showing the
    /// song's title, a box's live value fields) filled in, and each object that follows live
    /// values (`value_links`: a picture, how full a bar is, whether it shows) as they say. Set
    /// on the copy the screens draw, never saved.
    #[serde(skip)]
    pub layout_filled: Vec<Object>,
}

impl Slide {
    /// The longest a slide waits before it goes on by itself, in seconds: a day.
    pub const LONGEST_ADVANCE: f32 = 86_400.0;

    /// A wait of so many seconds as a slide may have it: one past a day is a day, and nothing, less
    /// than nothing or no number at all is none.
    fn bounded_advance(seconds: Option<f32>) -> Option<f32> {
        seconds.filter(|seconds| *seconds > 0.0).map(|seconds| seconds.min(Slide::LONGEST_ADVANCE))
    }

    /// Reads `advance` from a file, which may hold any number.
    fn read_advance<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<f32>, D::Error> {
        Ok(Slide::bounded_advance(Option::deserialize(from)?))
    }

    /// How long after it is put on screen the slide goes on by itself, if it does. Whatever number
    /// `advance` is, it is a time.
    pub fn goes_on_after(&self) -> Option<std::time::Duration> {
        Slide::bounded_advance(self.advance).map(std::time::Duration::from_secs_f32)
    }

    /// Whether the slide is a picture or video of the media bin and nothing else: it has no
    /// objects of its own, and puts media on screen when it goes on (Add to Song as Slide, a
    /// video dragged from the bin into a song).
    pub fn media_alone(&self) -> bool {
        self.objects.is_empty() && self.actions.iter().any(|action| matches!(action, crate::ShowAction::Media { .. }))
    }

    /// Whether the slide starts this timer when it goes on screen: it has a Start action for it.
    pub fn starts_timer(&self, timer: Uuid) -> bool {
        self.actions.contains(&crate::ShowAction::Timer { id: timer, act: crate::TimerDo::Start })
    }

    /// Makes the slide start this timer when it goes on screen, or not: one Start action for
    /// it, added after the slide's other actions, or none. Its other actions, and anything
    /// else it does to the timer, stay as they are. False when nothing changed.
    pub fn set_starts_timer(&mut self, timer: Uuid, on: bool) -> bool {
        let start = crate::ShowAction::Timer { id: timer, act: crate::TimerDo::Start };
        let before = self.actions.len();
        match (on, self.starts_timer(timer)) {
            (true, false) => self.actions.push(start),
            (false, true) => self.actions.retain(|action| *action != start),
            _ => {}
        }
        self.actions.len() != before
    }

    /// Whether a box on the slide shows this timer by name (not as the first one running).
    pub fn shows_timer(&self, timer: Uuid) -> bool {
        self.objects
            .iter()
            .any(|object| matches!(object.link, Some(crate::TextLink::Timer { id: Some(id), .. }) if id == timer))
    }

    /// Keeps "start when the slide is shown" true to the slide's boxes after an edit, given the
    /// slide as it was `before`: a timer the slide started and showed in a box, which no box
    /// shows any more, is no longer started (its box was deleted, or shows something else); and
    /// when exactly one box changed from that timer to another timer, the other one is started
    /// in its place. A timer started with no box showing it (dragged onto the slide, or added
    /// from the slide's menu) is never touched. False when nothing changed.
    pub fn follow_timer_boxes(&mut self, before: &Slide) -> bool {
        let shown = |slide: &Slide, object: Uuid| {
            slide.objects.iter().find(|have| have.id == object).and_then(|have| match have.link {
                Some(crate::TextLink::Timer { id, .. }) => id,
                _ => None,
            })
        };
        let mut changed = false;
        for was in &before.objects {
            let Some(old) = shown(before, was.id) else { continue };
            if self.shows_timer(old) || !self.starts_timer(old) {
                continue;
            }
            changed |= self.set_starts_timer(old, false);
            if let Some(new) = shown(self, was.id) {
                changed |= self.set_starts_timer(new, true);
            }
        }
        changed
    }

    /// Makes the slide run this macro when it goes on screen, once however often it is asked.
    /// False when it ran it already.
    pub fn add_macro(&mut self, made: Uuid) -> bool {
        let new = !self.macros.contains(&made);
        if new {
            self.macros.push(made);
        }
        new
    }

    /// Whether the slide does anything when it goes on screen: an action, or a macro.
    pub fn does_something(&self) -> bool {
        !self.actions.is_empty() || !self.macros.is_empty()
    }

    pub fn new(objects: Vec<Object>) -> Slide {
        Slide {
            id: Uuid::new_v4(),
            objects,
            label: None,
            notes: None,
            enabled: true,
            template: None,
            transition: None,
            actions: Vec::new(),
            macros: Vec::new(),
            hot_key: None,
            advance: None,
            check: None,
            all_at_once: false,
            words_hidden: false,
            end_mark: None,
            layout_filled: Vec::new(),
        }
    }

    /// Where a new box that shows a picture of its own (a web page, an NDI source, AirPlay) goes
    /// among the objects (the owner, 27 November: "land behind the words is fine"): just under
    /// the first box of words, over any picture behind them, so the words stay in front and in
    /// reach of a click; on top when the slide has no words.
    pub fn under_the_words(&self) -> usize {
        self.objects
            .iter()
            .position(|object| matches!(object.kind, ObjectKind::Text { .. }))
            .unwrap_or(self.objects.len())
    }

    /// Where a new picture or video goes among the objects (the owner's hand-off, 27 November):
    /// just above the slide's background, the run at the bottom of the layers of pictures,
    /// videos and shapes that cover the whole slide (an imported PowerPoint slide's Background
    /// is one), under everything else. So a logo added to a slide with a whole-slide background
    /// is seen, and it never lands over the words. A picture moved up over a text box or a shape
    /// doesn't count, nor does a web page, NDI source or AirPlay box; with no background at the
    /// bottom, it goes to the bottom.
    pub fn over_the_background(&self) -> usize {
        self.objects.iter().take_while(|object| object.is_background()).count()
    }

    /// A new slide laid out like this one (the same boxes, in the same places, with the same
    /// look) with no words in them, drawn with the same template. Shapes, pictures and web
    /// pages come as they are.
    pub fn empty_copy(&self) -> Slide {
        let objects = self
            .objects
            .iter()
            .map(|object| {
                let kind = match &object.kind {
                    ObjectKind::Text { style, .. } => ObjectKind::Text {
                        text: String::new(),
                        style: style.clone(),
                        spans: Vec::new(),
                        paragraphs: Vec::new(),
                    },
                    other @ (ObjectKind::Shape { .. }
                    | ObjectKind::Image { .. }
                    | ObjectKind::Web { .. }
                    | ObjectKind::Ndi { .. }
                    | ObjectKind::Mirror { .. }
                    | ObjectKind::Screen { .. }) => other.clone(),
                };
                Object { id: Uuid::new_v4(), kind, ..object.clone() }
            })
            .collect();
        Slide { template: self.template, ..Slide::new(objects) }
    }

    /// True when the slide has a song's words on it ([`Object::holds_song_words`]).
    pub fn has_song_words(&self) -> bool {
        self.objects.iter().any(Object::holds_song_words)
    }

    /// The text of the first text object with this role.
    pub fn text_for(&self, role: &Role) -> Option<&str> {
        self.objects.iter().find(|o| o.role.as_ref() == Some(role)).and_then(Object::as_text)
    }

    /// Each text object's role and words, in order. Two slides with the same words give the
    /// same list whatever their ids.
    pub fn texts(&self) -> Vec<(Option<Role>, String)> {
        self.objects.iter().filter_map(|o| Some((o.role.clone(), o.as_text()?.to_owned()))).collect()
    }
}

/// A named run of slides, such as "Verse 1" or "Chorus". Names may repeat in a presentation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub id: Uuid,
    pub name: String,
    pub color: Rgba,
    pub slides: Vec<Slide>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Presentation {
    pub id: Uuid,
    pub title: String,
    pub groups: Vec<Group>,
    /// Who wrote the song and who holds its rights, for the copyright line.
    #[serde(default, skip_serializing_if = "Copyright::is_empty")]
    pub copyright: Copyright,
    /// The theme the song is drawn with, by its id; `None` uses the theme songs use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<Uuid>,
    /// Orders of the song's groups to play it in, such as verse, chorus, verse, chorus.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arrangements: Vec<Arrangement>,
    /// The arrangement the song is played in, by its id; `None` plays the groups as written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrangement: Option<Uuid>,
    /// Next on the last slide goes back to the first, for a loop of announcements.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub loops: bool,
    /// How each slide gives way to the next, unless a slide has its own; `None` for the one
    /// chosen for all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<crate::Transition>,
    /// Where the song came from when it was copied out of the song catalog or another outside
    /// source (TimelyChurch); `None` for the church's own songs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog: Option<Box<CatalogOrigin>>,
}

/// What a song copied out of the song catalog, or made from another outside source such as
/// TimelyChurch, remembers of where it came from, so a later update can tell a song nobody has
/// touched from one the church has changed. Whoever reads it checks `source` first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogOrigin {
    /// The source it came from (`worshipleaderapp`, `timelychurch`).
    pub source: String,
    /// The source's key for the song (see `catalog::song_key`, `timelychurch::song_key`).
    pub key: String,
    /// The language the song is in at the source (`ru`, `uk`…); empty when the source doesn't
    /// say.
    pub language: String,
    /// The language of the translation that was put under the song's words, if one was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<String>,
    /// A fingerprint of the catalog's text the copy was made from.
    pub text_hash: String,
    /// A fingerprint of the song as the catalog last wrote it: the song is unchanged while it
    /// still has this fingerprint, and any edit gives it another.
    pub made_hash: String,
    /// When the copy was made, as a date (year-month-day).
    pub added: String,
    /// The fingerprint of a newer version of the song's text, which the catalog has and the
    /// church's changed copy has not taken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub newer: Option<String>,
    /// The catalog no longer has the song.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
}

/// An order to play a song's groups in. A group can come more than once, and a group left out
/// is not played.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arrangement {
    pub id: Uuid,
    pub name: String,
    /// The groups, by their ids, in the order they are played.
    pub groups: Vec<Uuid>,
    /// Made by SoftPresenter to sing the chorus after each verse, and changed by nobody since:
    /// it follows the song's groups when they change (see `chorus_after.rs`). Changing it by
    /// hand makes it the operator's, never touched again. Saved only when set, so older builds
    /// read the file as before.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto: bool,
}

/// A piece of an arrangement: a group sung once, or several times running (shown as one pill
/// marked ×2, ×3…). It is stored as the group listed that many times.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub group: Uuid,
    /// Where it starts in the arrangement's list of groups, and how many times it is listed.
    pub start: usize,
    pub count: usize,
}

/// The most times running a group can be sung in one piece.
pub const MOST_TIMES: usize = 20;

impl Arrangement {
    /// Its pieces in order: each group listed several times running is one piece.
    pub fn runs(&self) -> Vec<Run> {
        let mut runs: Vec<Run> = Vec::new();
        for (at, group) in self.groups.iter().enumerate() {
            match runs.last_mut() {
                Some(last) if last.group == *group => last.count += 1,
                _ => runs.push(Run { group: *group, start: at, count: 1 }),
            }
        }
        runs
    }

    /// Sets how many times running the piece starting at `start` is sung (1 to 20).
    pub fn set_times(&mut self, start: usize, times: usize) {
        let Some(run) = self.runs().into_iter().find(|run| run.start == start) else { return };
        let times = times.clamp(1, MOST_TIMES);
        self.groups.splice(run.start..run.start + run.count, std::iter::repeat_n(run.group, times));
    }

    /// Takes the piece starting at `start` out.
    pub fn remove_run(&mut self, start: usize) {
        if let Some(run) = self.runs().into_iter().find(|run| run.start == start) {
            self.groups.drain(run.start..run.start + run.count);
        }
    }

    /// Moves the piece starting at `from` to just before (or, with `after`, just after) the piece
    /// starting at `to`. Two pieces of the same group that come together are one piece after.
    pub fn move_run(&mut self, from: usize, to: usize, after: bool) {
        let mut runs = self.runs();
        let Some(moving) = runs.iter().position(|run| run.start == from) else { return };
        if !runs.iter().any(|run| run.start == to) || from == to {
            return;
        }
        let piece = runs.remove(moving);
        let Some(target) = runs.iter().position(|run| run.start == to) else { return };
        runs.insert(target + usize::from(after), piece);
        self.groups = runs.iter().flat_map(|run| std::iter::repeat_n(run.group, run.count)).collect();
    }
}

/// One slide of a song as it is sung: its place among the song's slides, its place in the
/// order sung, and whether it was sung earlier in that order (the same slide, again).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sung {
    pub slide: usize,
    pub step: usize,
    pub again: bool,
}

/// Where the slide at a place in the order sung stands in its arrangement: the piece, and which
/// time through it (from 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pass {
    pub run: usize,
    pub time: usize,
}

impl Presentation {
    /// With an arrangement, the slides in the order sung (a group sung again comes again, as
    /// the same slides), and the slides of the groups it leaves out, in their written order.
    /// `None` when the song is sung as written.
    pub fn sung(&self) -> Option<(Vec<Sung>, Vec<usize>)> {
        self.active_arrangement()?;
        let order = self.order();
        let mut seen = vec![false; self.slide_count()];
        let sung = order
            .iter()
            .enumerate()
            .map(|(step, slide)| {
                let again = seen.get(*slide).copied().unwrap_or(false);
                if let Some(seen) = seen.get_mut(*slide) {
                    *seen = true;
                }
                Sung { slide: *slide, step, again }
            })
            .collect();
        let left_out = (0..self.slide_count()).filter(|slide| !seen[*slide]).collect();
        Some((sung, left_out))
    }

    /// The first place in the order sung of each piece of the arrangement in use, and how many
    /// places one time through it takes (its group's slides).
    pub fn run_steps(&self) -> Vec<(usize, usize)> {
        let Some(arrangement) = self.active_arrangement() else { return Vec::new() };
        let length = |group: &Uuid| self.groups.iter().find(|have| have.id == *group).map_or(0, |g| g.slides.len());
        let mut step = 0;
        arrangement
            .runs()
            .iter()
            .map(|run| {
                let len = length(&run.group);
                let first = step;
                step += len * run.count;
                (first, len)
            })
            .collect()
    }

    /// Which piece of the arrangement the place `step` in the order sung is in, and which time
    /// through it.
    pub fn pass_at(&self, step: usize) -> Option<Pass> {
        let runs = self.active_arrangement()?.runs();
        self.run_steps().iter().zip(&runs).enumerate().find_map(|(at, ((first, len), run))| {
            let end = first + len * run.count;
            (*len > 0 && step >= *first && step < end).then(|| Pass { run: at, time: (step - first) / len + 1 })
        })
    }
}

/// A song's copyright details, as a CCLI report asks for them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Copyright {
    pub artist: String,
    pub author: String,
    pub publisher: String,
    pub year: String,
    /// The song's number in the CCLI catalogue.
    pub ccli_song: String,
}

impl Copyright {
    pub fn is_empty(&self) -> bool {
        *self == Copyright::default()
    }

    /// The copyright line shown on the screens: "Title" by the author, the year and publisher,
    /// the CCLI song number, and the church's CCLI licence number. Parts not known are left out.
    pub fn line(&self, title: &str, licence: &str) -> String {
        let mut parts = vec![format!("\u{201c}{title}\u{201d}")];
        let writer = if self.author.is_empty() { &self.artist } else { &self.author };
        if !writer.is_empty() {
            parts.push(writer.clone());
        }
        let held =
            [self.year.as_str(), self.publisher.as_str()].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>();
        if !held.is_empty() {
            parts.push(format!("\u{a9} {}", held.join(" ")));
        }
        if !self.ccli_song.is_empty() {
            parts.push(format!("CCLI Song # {}", self.ccli_song));
        }
        if !licence.is_empty() {
            parts.push(format!("CCLI License # {licence}"));
        }
        parts.join("  \u{b7}  ")
    }
}

impl Presentation {
    /// Gives back the room its lists and words have and don't use. A list made one item at a time
    /// has room for four after the first: a slide of one box would take the memory of four.
    pub fn shrink_to_fit(&mut self) {
        self.groups.shrink_to_fit();
        for group in &mut self.groups {
            group.slides.shrink_to_fit();
            for slide in &mut group.slides {
                slide.objects.shrink_to_fit();
                slide.actions.shrink_to_fit();
                slide.macros.shrink_to_fit();
                for object in &mut slide.objects {
                    if let ObjectKind::Text { text, spans, paragraphs, .. } = &mut object.kind {
                        text.shrink_to_fit();
                        spans.shrink_to_fit();
                        paragraphs.shrink_to_fit();
                    }
                }
            }
        }
        self.arrangements.shrink_to_fit();
        for arrangement in &mut self.arrangements {
            arrangement.groups.shrink_to_fit();
        }
    }

    pub fn slide_count(&self) -> usize {
        self.groups.iter().map(|g| g.slides.len()).sum()
    }

    /// The arrangement the song is played in, if one is chosen and still there.
    pub fn active_arrangement(&self) -> Option<&Arrangement> {
        let id = self.arrangement?;
        self.arrangements.iter().find(|arrangement| arrangement.id == id)
    }

    /// The slides, by their places, in the order they are played: the chosen arrangement's
    /// groups in turn, or the groups as written when no arrangement is chosen. A group the song
    /// no longer has is passed over; if none of the arrangement's groups is left, the groups
    /// are played as written.
    pub fn order(&self) -> Vec<usize> {
        let mut starts = Vec::with_capacity(self.groups.len());
        let mut at = 0;
        for group in &self.groups {
            starts.push(at);
            at += group.slides.len();
        }
        let written = || (0..at).collect::<Vec<usize>>();
        let Some(arrangement) = self.active_arrangement() else { return written() };
        let order: Vec<usize> = arrangement
            .groups
            .iter()
            .filter_map(|id| self.groups.iter().position(|group| group.id == *id))
            .flat_map(|index| starts[index]..starts[index] + self.groups[index].slides.len())
            .collect();
        if order.is_empty() { written() } else { order }
    }

    /// A new arrangement with the groups as written, named `named(n)` with the first number from
    /// 1 that no arrangement of the song has (the app gives the name in its language, such as
    /// "Arrangement 2").
    pub fn new_arrangement(&self, named: impl Fn(usize) -> String) -> Arrangement {
        let taken = |name: &str| self.arrangements.iter().any(|arrangement| arrangement.name == name);
        let name = (1..).map(named).find(|name| !taken(name)).unwrap_or_default();
        Arrangement {
            id: Uuid::new_v4(),
            name,
            groups: self.groups.iter().map(|group| group.id).collect(),
            auto: false,
        }
    }

    /// The slide at a flat index across all groups, in order, with its group.
    pub fn slide(&self, index: usize) -> Option<(&Group, &Slide)> {
        let mut remaining = index;
        for group in &self.groups {
            if let Some(slide) = group.slides.get(remaining) {
                return Some((group, slide));
            }
            remaining -= group.slides.len();
        }
        None
    }

    /// A copy with the words of one slide's main and translation text replaced. The slide and
    /// its objects keep their ids, places and everything else. An empty text removes that
    /// object; if the slide would be left with no objects, or there is no such slide, returns
    /// `None`.
    pub fn with_slide_text(&self, index: usize, primary: &str, translation: &str) -> Option<Presentation> {
        let mut copy = self.clone();
        let mut remaining = index;
        for group in &mut copy.groups {
            if let Some(slide) = group.slides.get_mut(remaining) {
                slide.set_words(primary, translation);
                return (!slide.objects.is_empty()).then_some(copy);
            }
            remaining -= group.slides.len();
        }
        None
    }

    /// A copy with one slide replaced by an edited version of it. Returns `None` if there is no
    /// slide at that position.
    pub fn with_slide(&self, index: usize, slide: Slide) -> Option<Presentation> {
        let mut copy = self.clone();
        let mut remaining = index;
        for group in &mut copy.groups {
            if let Some(slot) = group.slides.get_mut(remaining) {
                *slot = slide;
                return Some(copy);
            }
            remaining -= group.slides.len();
        }
        None
    }

    /// Where the slide with this id is, by its place in the whole song: `near` when that place has
    /// it (a file made elsewhere can have two slides of one id), else the first that does.
    pub fn place_of_slide(&self, id: Uuid, near: usize) -> Option<usize> {
        let has = |(_, slide): (&Group, &Slide)| slide.id == id;
        if self.slide(near).is_some_and(has) {
            return Some(near);
        }
        self.slides().position(has)
    }

    /// Whether two versions of a song have any slide in common, by its id.
    pub fn shares_slides(&self, other: &Presentation) -> bool {
        let ids: std::collections::HashSet<Uuid> = self.slides().map(|(_, slide)| slide.id).collect();
        other.slides().any(|(_, slide)| ids.contains(&slide.id))
    }

    /// The group a slide is in, and where in that group, by its place in the whole song.
    fn locate(&self, index: usize) -> Option<(usize, usize)> {
        let mut remaining = index;
        for (at, group) in self.groups.iter().enumerate() {
            if remaining < group.slides.len() {
                return Some((at, remaining));
            }
            remaining -= group.slides.len();
        }
        None
    }

    /// A copy with the slides at `moving` taken out and put, in the order they were in, just
    /// before the slide at `to` (or just after it, with `after`), in that slide's group. A group
    /// left with no slides goes, and so does its place in the arrangements. Returns the copy and,
    /// for each slide's place before, its place after. `None` if a place is not a slide, `to` is
    /// one of those moving, or nothing would move.
    pub fn with_slides_moved(&self, moving: &[usize], to: usize, after: bool) -> Option<(Presentation, Vec<usize>)> {
        let count = self.slide_count();
        if moving.is_empty() || to >= count || moving.contains(&to) || moving.iter().any(|at| *at >= count) {
            return None;
        }
        // Every slide, by its place before, in its group.
        let mut place = 0;
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for group in &self.groups {
            groups.push((place..place + group.slides.len()).collect());
            place += group.slides.len();
        }
        let mut carried: Vec<usize> = moving.to_vec();
        carried.sort_unstable();
        carried.dedup();
        for group in &mut groups {
            group.retain(|at| !carried.contains(at));
        }
        let (target, at) = groups.iter().enumerate().find_map(|(g, slides)| {
            slides.iter().position(|have| *have == to).map(|at| (g, at + usize::from(after)))
        })?;
        groups[target].splice(at..at, carried.iter().copied());
        let order: Vec<usize> = groups.iter().flatten().copied().collect();
        if order.iter().enumerate().all(|(new, old)| new == *old) {
            return None;
        }
        // The slides themselves, group by group; a group left empty goes.
        let slides: Vec<&Slide> = self.groups.iter().flat_map(|group| &group.slides).collect();
        let mut copy = self.clone();
        let mut gone = Vec::new();
        for (group, places) in copy.groups.iter_mut().zip(&groups) {
            group.slides = places.iter().map(|old| slides[*old].clone()).collect();
            if group.slides.is_empty() {
                gone.push(group.id);
            }
        }
        copy.groups.retain(|group| !group.slides.is_empty());
        for arrangement in &mut copy.arrangements {
            arrangement.groups.retain(|id| !gone.contains(id));
        }
        copy.follow_parts_from(self);
        let mut new_of_old = vec![0; count];
        for (new, old) in order.iter().enumerate() {
            new_of_old[*old] = new;
        }
        Some((copy, new_of_old))
    }

    /// A copy without one slide. A group left empty goes too (and the automatic arrangement
    /// follows). `None` if there is no such slide.
    pub fn without_slide(&self, index: usize) -> Option<Presentation> {
        let (group, at) = self.locate(index)?;
        let mut copy = self.clone();
        copy.groups[group].slides.remove(at);
        if copy.groups[group].slides.is_empty() {
            copy.groups.remove(group);
            copy.follow_parts_from(self);
        }
        Some(copy)
    }

    /// A copy with a slide put just after the one at `index`, in the same group, given new ids
    /// so it is a slide of its own. `None` if there is no slide there.
    pub fn with_slide_after(&self, index: usize, slide: &Slide) -> Option<Presentation> {
        self.with_slides_after(index, std::slice::from_ref(slide))
    }

    /// A copy with slides put, in order, just after the one at `index`, in the same group, each
    /// given new ids so it is a slide of its own. `None` if there is no slide there.
    pub fn with_slides_after(&self, index: usize, slides: &[Slide]) -> Option<Presentation> {
        self.with_slides_beside(index, slides, true)
    }

    /// A copy with new slides beside the slide at `index`, in its group. In an empty
    /// presentation, inserting before position zero creates the first slides.
    pub fn with_slides_beside(&self, index: usize, slides: &[Slide], after: bool) -> Option<Presentation> {
        if slides.is_empty() {
            return Some(self.clone());
        }
        let mut copy = self.clone();
        let (group, at) = match self.locate(index) {
            Some((group, at)) => (group, at + usize::from(after)),
            None if index == 0 && !after && self.slide_count() == 0 => {
                if copy.groups.is_empty() {
                    copy.groups.push(Group {
                        id: Uuid::new_v4(),
                        name: String::new(),
                        color: crate::group_color(""),
                        slides: Vec::new(),
                    });
                }
                (0, 0)
            }
            None => return None,
        };
        let fresh = slides.iter().cloned().map(|mut slide| {
            slide.id = Uuid::new_v4();
            for object in &mut slide.objects {
                object.id = Uuid::new_v4();
            }
            slide
        });
        copy.groups[group].slides.splice(at..at, fresh);
        Some(copy)
    }

    /// A copy where these slides (by their places) are a group of this name, as Group does for
    /// several slides picked together: one slide alone is [`with_group_starting`]; with several,
    /// each run of them in a row becomes a group of that name, and the slide after a run goes on
    /// in the group it was in. `None` if a place has no slide.
    ///
    /// [`with_group_starting`]: Self::with_group_starting
    pub fn with_group_over(&self, slides: &[usize], name: &str) -> Option<Presentation> {
        let mut places = slides.to_vec();
        places.sort_unstable();
        places.dedup();
        if let [one] = places.as_slice() {
            return self.with_group_starting(*one, name);
        }
        let mut copy = self.clone();
        // Runs of slides in a row, from the last, so each split leaves the earlier places as
        // they were.
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for at in places {
            match runs.last_mut() {
                Some((_, end)) if *end + 1 == at => *end = at,
                _ => runs.push((at, at)),
            }
        }
        for (start, end) in runs.into_iter().rev() {
            let (group, _) = copy.locate(end)?;
            let was = copy.groups[group].name.clone();
            if copy.locate(end + 1).is_some_and(|(after, _)| after == group) {
                copy = copy.with_group_starting(end + 1, &was)?;
            }
            // The run's first slide, and each slide in it that starts a group of its own.
            for at in (start..=end).rev() {
                if at == start || copy.locate(at)?.1 == 0 {
                    copy = copy.with_group_starting(at, name)?;
                }
            }
        }
        Some(copy)
    }

    /// A copy where a group with this name starts at the slide at `index`: the slide and the
    /// rest of its group become a group of that name, in its colour. A slide that already
    /// starts its group renames the group. The automatic arrangement follows the groups. `None`
    /// if there is no slide there.
    pub fn with_group_starting(&self, index: usize, name: &str) -> Option<Presentation> {
        let (group, at) = self.locate(index)?;
        let mut copy = self.clone();
        let color = crate::group_color(name);
        if at == 0 {
            let renamed = &mut copy.groups[group];
            renamed.name = name.to_owned();
            renamed.color = color;
        } else {
            let tail = copy.groups[group].slides.split_off(at);
            let started = Group { id: Uuid::new_v4(), name: name.to_owned(), color, slides: tail };
            // Wherever an arrangement plays the group that was split, it plays the new one after.
            let (split, new) = (copy.groups[group].id, started.id);
            for arrangement in &mut copy.arrangements {
                arrangement.groups = arrangement
                    .groups
                    .iter()
                    .flat_map(|id| if *id == split { vec![*id, new] } else { vec![*id] })
                    .collect();
            }
            copy.groups.insert(group + 1, started);
        }
        copy.follow_parts_from(self);
        Some(copy)
    }

    /// A copy with a new, empty slide at the end, and that slide's position. The new slide is
    /// laid out like the one before it (the same boxes, in the same places, with the same
    /// look) with no words in them, and joins the last group. A song with no slides gets a
    /// first one with a main-language box.
    pub fn with_slide_added(&self) -> (Presentation, usize) {
        let mut copy = self.clone();
        let slide = match copy.groups.iter().rev().find_map(|group| group.slides.last()) {
            Some(last) => last.empty_copy(),
            None => Slide::new(vec![Object::text(Role::primary(), "")]),
        };
        if copy.groups.is_empty() {
            copy.groups.push(Group {
                id: Uuid::new_v4(),
                name: String::new(),
                color: Rgba::rgb(128, 128, 128),
                slides: Vec::new(),
            });
        }
        if let Some(group) = copy.groups.last_mut() {
            group.slides.push(slide);
        }
        let index = copy.slide_count() - 1;
        (copy, index)
    }

    /// Every slide with its group, in order.
    pub fn slides(&self) -> impl Iterator<Item = (&Group, &Slide)> {
        self.groups.iter().flat_map(|g| g.slides.iter().map(move |s| (g, s)))
    }
}

/// The saved settings of a live NDI item in the media bin.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NdiMedia {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default)]
    pub muted: bool,
}

impl NdiMedia {
    /// Whether it is the screen of an iPhone, iPad or Mac.
    pub fn is_airplay(&self) -> bool {
        self.source.as_deref().is_some_and(|source| input_kind(source) == InputKind::AirPlay)
    }

    /// How a new one is shown until a person chooses: a camera or an NDI source fills the screen,
    /// as a video does. The screen of a phone is shown whole: what is at its edges matters, and it
    /// turns while it is shown.
    pub fn first_fit(&self) -> ImageFit {
        if self.is_airplay() { ImageFit::Fit } else { ImageFit::Fill }
    }
}

/// What the video does after its last picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoEnd {
    Stop,
    Clear,
    Loop,
    Next,
}

impl VideoEnd {
    pub fn code(self) -> &'static str {
        match self {
            Self::Stop => "stop",
            Self::Clear => "clear",
            Self::Loop => "loop",
            Self::Next => "next",
        }
    }

    pub fn from_looping(looping: bool) -> Self {
        if looping { Self::Loop } else { Self::Stop }
    }
}

/// The video's settings shared by all the places its media item can play. How loud it plays
/// isn't one of them: that is one level for all video, kept with the app's settings. A level a
/// list from before kept with a video (`volume`) is passed over.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct VideoSettings {
    /// Absent in older lists, which use the layer's original looping behaviour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_action: Option<VideoEnd>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub starts_at: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<f64>,
}

/// A picture, video or live source that can be shown behind the words. Only what
/// identifies it is kept here; the pixels are loaded by the app.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaItem {
    pub id: Uuid,
    /// The name shown under its thumbnail.
    pub name: String,
    /// A file path, or a stable playlist reference for a live source.
    pub path: std::path::PathBuf,
    /// How it fills the screen: cropped to fill it (the usual), fitted inside it, or stretched.
    pub fit: ImageFit,
    /// Nobody has chosen `fit`: a new video's follows its shape once its size is known.
    pub fit_by_shape: bool,
    /// A video starts again at its end; one that doesn't stays on its last picture.
    pub looping: bool,
    pub video: VideoSettings,
    /// Which of the sample backgrounds the app comes with this is, by the file name it came as
    /// ("Olive.jpg"); `None` for any other file. It stays when the file is renamed.
    pub sample: Option<String>,
    pub ndi: Option<NdiMedia>,
}

impl MediaItem {
    /// A live source has its own reference even when several items show the same source.
    pub fn ndi(id: Uuid, name: String, settings: NdiMedia) -> MediaItem {
        MediaItem {
            id,
            fit: settings.first_fit(),
            ndi: Some(settings),
            fit_by_shape: false,
            ..Self::new(name, std::path::PathBuf::from(format!(".ndi/{id}")))
        }
    }

    pub fn ndi_source(&self) -> Option<&str> {
        self.ndi.as_ref()?.source.as_deref().filter(|name| !name.is_empty())
    }

    /// The same item with a fit of its own: one kept with it, or chosen by a person.
    pub fn with_fit(self, fit: ImageFit) -> MediaItem {
        MediaItem { fit, fit_by_shape: false, ..self }
    }

    /// A file new to the media bin: a video loops. It fills the screen, but for a video taller than it
    /// is wide, which is shown whole (`fit_by_shape`).
    pub fn new(name: String, path: std::path::PathBuf) -> MediaItem {
        MediaItem {
            id: Uuid::new_v4(),
            name,
            path,
            fit: ImageFit::Fill,
            fit_by_shape: true,
            looping: true,
            video: VideoSettings::default(),
            sample: None,
            ndi: None,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_old_text_object_loads_without_its_own_fill() {
        let object: Object = serde_json::from_str(
            r#"{"id":"00000000-0000-0000-0000-000000000001","name":"Main","role":"primary","kind":"text","text":"Words"}"#,
        )
        .unwrap();
        assert_eq!(object.as_text(), Some("Words"));
        assert_eq!((object.fill, &object.gradient), (None, &None));
        let filled = Object { fill: Some(Rgba::rgb(20, 40, 60)), ..object };
        assert_eq!(serde_json::from_str::<Object>(&serde_json::to_string(&filled).unwrap()).unwrap(), filled);
    }

    #[test]
    fn a_slide_goes_on_after_a_day_at_most_whatever_its_file_says() {
        use std::time::Duration;
        let after = |advance| Slide { advance: Some(advance), ..Slide::new(Vec::new()) }.goes_on_after();
        assert_eq!(Slide::new(Vec::new()).goes_on_after(), None);
        assert_eq!(after(2.5), Some(Duration::from_millis(2500)));
        let day = Some(Duration::from_secs(86_400));
        for long in [86_400.0, 1e30, f32::MAX, f32::INFINITY] {
            assert_eq!(after(long), day, "{long}");
        }
        for none in [0.0, -0.0, -1.0, -1e30, f32::NEG_INFINITY, f32::NAN] {
            assert_eq!(after(none), None, "{none}");
        }
        // As a song's file brings it: a number too large for an f32 is read as endless.
        let mut slide = serde_json::to_value(Slide::new(Vec::new())).unwrap();
        for (said, read) in [
            ("1e30", Some(86_400.0)),
            ("1e300", Some(86_400.0)),
            ("8.5", Some(8.5)),
            ("0", None),
            ("-1e30", None),
            ("null", None),
        ] {
            slide["advance"] = serde_json::from_str(said).unwrap();
            assert_eq!(serde_json::from_value::<Slide>(slide.clone()).unwrap().advance, read, "{said}");
        }
    }

    /// The owner, 26 November: a web page, an AirPlay box and an NDI source fill the slide,
    /// edge to edge, when made; a shape keeps its own size.
    #[test]
    fn a_web_page_an_airplay_box_and_an_ndi_source_cover_the_whole_slide() {
        let whole = SlideRect { x: 0.0, y: 0.0, w: crate::SLIDE_WIDTH, h: crate::SLIDE_HEIGHT };
        assert_eq!(crate::WHOLE_SLIDE, whole);
        assert_eq!(Object::web(String::new()).frame, Some(whole), "a web page");
        assert_eq!(Object::mirror().frame, Some(whole), "an AirPlay box");
        assert_eq!(Object::ndi("PC (Camera 1)".to_owned()).frame, Some(whole), "an NDI source");
        assert_ne!(Object::shape(Shape::Star).frame, Some(whole), "a shape");
    }

    /// Such a box goes just under the first box of words, and on top with none.
    #[test]
    fn a_box_with_a_picture_of_its_own_goes_under_the_first_words() {
        let picture = || Object::image("a.png".to_owned(), "A".to_owned(), 16, 9);
        let words = |text: &str| Object::text(Role::primary(), text.to_owned());
        let slide = Slide::new(vec![picture(), words("One"), Object::shape(Shape::Star), words("Two")]);
        assert_eq!(slide.under_the_words(), 1);
        assert_eq!(Slide::new(vec![picture(), Object::shape(Shape::Star)]).under_the_words(), 2);
        assert_eq!(Slide::new(Vec::new()).under_the_words(), 0);
    }

    /// A new picture goes just above the background at the bottom: pictures, videos and shapes
    /// that reach all four edges of the slide; one over the words doesn't count.
    #[test]
    fn a_new_picture_goes_just_above_the_background() {
        let picture = || Object::image("a.png".to_owned(), "A".to_owned(), 16, 9);
        let words = || Object::text(Role::primary(), "Words".to_owned());
        assert_eq!(Slide::new(vec![picture(), picture(), words(), picture()]).over_the_background(), 2);
        assert_eq!(Slide::new(vec![words(), picture()]).over_the_background(), 0);
        assert_eq!(Slide::new(vec![Object::shape(Shape::Star), picture()]).over_the_background(), 0);
        assert_eq!(Slide::new(Vec::new()).over_the_background(), 0);
        // A shape over the whole slide at the bottom (an imported PowerPoint slide's Background)
        // is background too; a smaller one, or a web page, NDI or AirPlay box, isn't.
        let fill = || {
            let mut background = Object::shape(Shape::Rectangle);
            background.frame = Some(crate::WHOLE_SLIDE);
            background
        };
        assert_eq!(Slide::new(vec![fill(), words()]).over_the_background(), 1);
        assert_eq!(Slide::new(vec![fill(), picture(), words()]).over_the_background(), 2);
        assert_eq!(Slide::new(vec![Object::shape(Shape::Rectangle), words()]).over_the_background(), 0);
        // Reaching only three edges, it doesn't count; at or beyond all four, whatever its fill
        // or opacity, it does.
        let mut short = fill();
        short.frame = Some(SlideRect { x: 0.0, y: 0.0, w: crate::SLIDE_WIDTH, h: crate::SLIDE_HEIGHT - 1.0 });
        assert_eq!(Slide::new(vec![short, words()]).over_the_background(), 0);
        let mut beyond = fill();
        beyond.frame =
            Some(SlideRect { x: -20.0, y: -10.0, w: crate::SLIDE_WIDTH + 40.0, h: crate::SLIDE_HEIGHT + 20.0 });
        beyond.fill = None;
        beyond.opacity = 0.2;
        assert_eq!(Slide::new(vec![beyond, words()]).over_the_background(), 1);
        for display in [Object::web(String::new()), Object::ndi(String::new()), Object::mirror()] {
            assert_eq!(Slide::new(vec![display, words()]).over_the_background(), 0);
        }
    }

    #[test]
    fn several_slides_paste_in_order_after_one_as_slides_of_their_own() {
        let song = crate::parse_song_text("Song", "One\n\nTwo\n\nThree\n");
        let copies: Vec<Slide> = song.slides().take(2).map(|(_, slide)| slide.clone()).collect();
        let pasted = song.with_slides_after(2, &copies).unwrap();
        let words: Vec<&str> = pasted.slides().map(|(_, s)| s.text_for(&Role::primary()).unwrap_or("")).collect();
        assert_eq!(words, ["One", "Two", "Three", "One", "Two"]);
        assert_ne!(pasted.slide(3).unwrap().1.id, song.slide(0).unwrap().1.id, "new ids");
        assert!(song.with_slides_after(9, &copies).is_none());
    }

    #[test]
    fn slides_move_into_the_group_of_the_slide_they_are_dropped_by() {
        let words = |text: &str| Slide::new(vec![Object::text(Role::primary(), text.to_owned())]);
        let group = |name: &str, texts: &[&str]| Group {
            id: Uuid::new_v4(),
            name: name.to_owned(),
            color: crate::group_color(name),
            slides: texts.iter().map(|t| words(t)).collect(),
        };
        let mut song = Presentation {
            id: Uuid::new_v4(),
            title: "Song".to_owned(),
            groups: vec![group("Verse 1", &["a", "b"]), group("Chorus", &["c"]), group("Verse 2", &["d", "e"])],
            copyright: Copyright::default(),
            theme: None,
            arrangements: Vec::new(),
            arrangement: None,
            loops: false,
            transition: None,
            catalog: None,
        };
        let verse = song.groups[0].id;
        let chorus = song.groups[1].id;
        song.arrangements = vec![Arrangement {
            id: Uuid::new_v4(),
            name: "As sung".to_owned(),
            groups: vec![verse, chorus, verse],
            auto: false,
        }];
        let texts = |song: &Presentation| -> Vec<(String, String)> {
            song.groups
                .iter()
                .flat_map(|g| {
                    g.slides
                        .iter()
                        .map(move |s| (g.name.clone(), s.text_for(&Role::primary()).unwrap_or("").to_owned()))
                })
                .collect()
        };
        // One slide, after another in a later group: it joins that group.
        let (moved, places) = song.with_slides_moved(&[0], 3, true).unwrap();
        assert_eq!(
            texts(&moved),
            [("Verse 1", "b"), ("Chorus", "c"), ("Verse 2", "d"), ("Verse 2", "a"), ("Verse 2", "e")]
                .map(|(g, t)| (g.to_owned(), t.to_owned()))
        );
        assert_eq!(places, [3, 0, 1, 2, 4]);
        // Two picked slides together, before the first: they keep their order.
        let (moved, places) = song.with_slides_moved(&[4, 2], 0, false).unwrap();
        assert_eq!(texts(&moved).iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>(), ["c", "e", "a", "b", "d"]);
        assert_eq!(places, [2, 3, 0, 4, 1]);
        // The Chorus emptied goes, from the groups and from the arrangement.
        assert_eq!(moved.groups.len(), 2);
        assert_eq!(moved.arrangements[0].groups, [verse, verse]);
        // Nothing to do: dropped where it already is, or onto itself.
        assert!(song.with_slides_moved(&[1], 2, false).is_none());
        assert!(song.with_slides_moved(&[1], 1, true).is_none());
        assert!(song.with_slides_moved(&[9], 1, true).is_none());
    }

    use super::*;

    #[test]
    fn a_reflowed_song_keeps_each_slides_look_and_takes_the_new_words() {
        let mut song = crate::parse_song_text("Song", "[Verse 1]\nA\n--\nА\n\nB\n\n[Chorus]\nC\n");
        song.groups[0].slides[0].label = Some("Repeat".to_owned());
        let crate::ObjectKind::Text { style, .. } = &mut song.groups[0].slides[0].objects[0].kind else { panic!() };
        style.size = Some(40.0);
        let text =
            crate::to_song_text(&song).replace("A\n", "A changed\n").replace("[Chorus]\nC\n", "[Chorus]\nC\n\nD\n");
        let again = song.reflowed(&text);
        assert_eq!(again.slide_count(), 4);
        let (_, first) = again.slide(0).unwrap();
        assert_eq!(first.text_for(&Role::primary()), Some("A changed"));
        assert_eq!(first.label.as_deref(), Some("Repeat"));
        assert_eq!(first.id, song.slide(0).unwrap().1.id, "the slide keeps its id");
        let crate::ObjectKind::Text { style, .. } = &first.objects[0].kind else { panic!() };
        assert_eq!(style.size, Some(40.0), "and its look");
        assert_eq!(again.slide(3).unwrap().1.text_for(&Role::primary()), Some("D"));
        // Unchanged text gives the same song.
        assert_eq!(song.reflowed(&crate::to_song_text(&song)), song);
    }

    #[test]
    fn the_copyright_line_leaves_out_what_is_not_known() {
        let full = Copyright {
            artist: "The Band".to_owned(),
            author: "A. Writer".to_owned(),
            publisher: "Songs Ltd".to_owned(),
            year: "2024".to_owned(),
            ccli_song: "1234567".to_owned(),
        };
        assert_eq!(
            full.line("Steady Ground", "998877"),
            "\u{201c}Steady Ground\u{201d}  \u{b7}  A. Writer  \u{b7}  \u{a9} 2024 Songs Ltd  \u{b7}  CCLI Song # 1234567  \u{b7}  CCLI License # 998877"
        );
        let little = Copyright { artist: "The Band".to_owned(), ..Copyright::default() };
        assert_eq!(little.line("Song", ""), "\u{201c}Song\u{201d}  \u{b7}  The Band");
        assert!(Copyright::default().is_empty());
    }

    #[test]
    fn slides_are_removed_copied_in_and_start_groups() {
        let song = crate::parse_song_text("Song", "[Verse 1]\nA\n\nB\n\nC\n\n[Chorus]\nD\n");
        let words = |song: &Presentation| {
            song.slides()
                .map(|(g, s)| format!("{}:{}", g.name, s.objects[0].as_text().unwrap_or("")))
                .collect::<Vec<_>>()
        };
        // Removing the chorus's only slide removes the chorus.
        let fewer = song.without_slide(3).unwrap();
        assert_eq!(words(&fewer), ["Verse 1:A", "Verse 1:B", "Verse 1:C"]);
        assert!(song.without_slide(9).is_none());
        // A copied slide goes in after another, in its group, with ids of its own.
        let copied = song.slide(0).unwrap().1.clone();
        let more = song.with_slide_after(1, &copied).unwrap();
        assert_eq!(words(&more), ["Verse 1:A", "Verse 1:B", "Verse 1:A", "Verse 1:C", "Chorus:D"]);
        assert_ne!(more.slide(2).unwrap().1.id, copied.id);
        // Marking B as the start of a Pre-chorus splits the verse there.
        let split = song.with_group_starting(1, "Pre-chorus").unwrap();
        assert_eq!(words(&split), ["Verse 1:A", "Pre-chorus:B", "Pre-chorus:C", "Chorus:D"]);
        assert_eq!(split.groups[1].color, crate::group_color("Pre-chorus"));
        // On a group's first slide it renames the group.
        let renamed = song.with_group_starting(3, "Bridge").unwrap();
        assert_eq!(words(&renamed), ["Verse 1:A", "Verse 1:B", "Verse 1:C", "Bridge:D"]);
        // Several picked together: just they become the group, and the verse goes on after.
        let over = song.with_group_over(&[1], "Pre-chorus").unwrap();
        assert_eq!(words(&over), words(&split), "one alone starts the group, as before");
        let over = song.with_group_over(&[1, 0], "Tag").unwrap();
        assert_eq!(words(&over), ["Tag:A", "Tag:B", "Verse 1:C", "Chorus:D"]);
        let over = song.with_group_over(&[0, 2, 3], "Tag").unwrap();
        assert_eq!(words(&over), ["Tag:A", "Verse 1:B", "Tag:C", "Tag:D"]);
        assert!(song.with_group_over(&[1, 9], "Tag").is_none());
    }

    #[test]
    fn a_slide_added_at_the_end_is_laid_out_like_the_one_before_with_no_words() {
        let song = crate::parse_song_text("Song", "[Verse 1]\nOne\n--\nОдин\n\n[Chorus]\nTwo\n--\nДва\n");
        let (longer, at) = song.with_slide_added();
        assert_eq!((longer.slide_count(), at), (3, 2));
        let (group, added) = longer.slide(at).unwrap();
        assert_eq!(group.name, "Chorus");
        let (_, before) = longer.slide(1).unwrap();
        assert_eq!(added.objects.len(), before.objects.len());
        for (new, old) in added.objects.iter().zip(&before.objects) {
            assert_eq!((new.role.clone(), new.frame, new.as_text()), (old.role.clone(), old.frame, Some("")));
            assert_ne!(new.id, old.id);
        }
        // A song with nothing in it gets a first slide with a main box.
        let empty = Presentation {
            id: Uuid::new_v4(),
            title: "Empty".to_owned(),
            groups: Vec::new(),
            copyright: Copyright::default(),
            theme: None,
            arrangements: Vec::new(),
            arrangement: None,
            loops: false,
            transition: None,
            catalog: None,
        };
        let (first, at) = empty.with_slide_added();
        assert_eq!((first.slide_count(), at), (1, 0));
        assert_eq!(first.slide(0).unwrap().1.objects[0].role, Some(Role::primary()));
    }

    #[test]
    fn a_songs_words_are_those_of_its_main_and_translation_boxes() {
        let words = |object: Object| Slide::new(vec![object]).has_song_words();
        assert!(words(Object::text(Role::primary(), "One")));
        assert!(words(Object::text(Role::translation(), "Uno")));
        // No words in the box, or the box hidden.
        assert!(!words(Object::text(Role::primary(), "  \n")));
        let mut hidden = Object::text(Role::primary(), "One");
        hidden.hidden = true;
        assert!(!words(hidden));
        // A box of another role, or of none (a deck's text box, a caption), and what isn't text.
        assert!(!words(Object::text(Role("title".to_owned()), "Song")));
        assert!(!words(Object::text(Role::reference(), "John 3:16")));
        let mut loose = Object::text(Role::primary(), "A caption");
        loose.role = None;
        assert!(!words(loose));
        assert!(!words(Object::shape(Shape::Rectangle)));
        assert!(!Slide::new(Vec::new()).has_song_words());
    }

    #[test]
    fn hidden_words_are_marked_not_drawn_and_the_rest_is_kept() {
        let mut main = Object::text(Role::primary(), "Light rises\nover the quiet hills\nand sings");
        main.frame = Some(SlideRect { x: 100.0, y: 600.0, w: 1720.0, h: 300.0 });
        main.fill = Some(Rgba::rgb(10, 20, 30));
        main.stroke = Some(StrokeLook { width: 4.0, color: Rgba::WHITE });
        // Delivered a paragraph at a time, a click each: three clicks.
        main.build_in =
            Some(crate::Build { on_click: true, by_paragraph: true, ..crate::Build::of(crate::BuildEffect::Dissolve) });
        if let ObjectKind::Text { style, spans, .. } = &mut main.kind {
            style.size = Some(80.0);
            spans.push(crate::TextSpan::new(0, 5, crate::SpanStyle { italic: Some(true), ..Default::default() }));
        }
        let translation = Object::text(Role::translation(), "Свет встаёт");
        let mut title = Object::text(Role("title".to_owned()), "[Song Title]");
        title.link = Some(crate::TextLink::SongTitle);
        let bar = Object::shape(Shape::Rectangle);
        // A picture that comes in on the click after the words.
        let mut picture = Object::image("church.png".to_owned(), "Picture".to_owned(), 200, 100);
        picture.build_in = Some(crate::Build { on_click: true, ..crate::Build::of(crate::BuildEffect::Dissolve) });
        let mut slide = Slide::new(vec![bar, main, translation, title, picture]);
        slide.label = Some("Ending".to_owned());
        slide.notes = Some("Slow down".to_owned());
        slide.template = Some(Uuid::new_v4());
        slide.transition = Some(crate::Transition::default());
        slide.actions = vec![crate::ShowAction::Clear { what: crate::ClearWhat::Media }];
        let before = slide.clone();

        let shown = Slide { words_hidden: true, ..slide.clone() };
        assert!(shown.words_hidden && !slide.words_hidden);
        // Nothing else changes: the words, the boxes, the pictures and shapes, the slide's id,
        // template, transition and actions are all as they were...
        assert_eq!(Slide { words_hidden: false, ..shown.clone() }, slide);
        // ...so its builds keep their steps, three for the paragraphs and one for the picture,
        // and each step shows what it shows with the words.
        assert_eq!(shown.click_steps(), slide.click_steps());
        assert_eq!(shown.click_steps().len(), 4);
        let theme = crate::Theme::builtin();
        for step in 0..=4 {
            let hidden_at = |slide: &Slide| -> Vec<bool> {
                slide.built(&theme, crate::BuildClock::settled(step)).0.objects.iter().map(|o| o.hidden).collect()
            };
            assert_eq!(hidden_at(&shown), hidden_at(&slide), "step {step}");
        }
        // The words are never saved hidden, and the song's own words are never changed.
        let saved = serde_json::to_string(&shown).unwrap();
        assert!(!saved.contains("words_hidden"), "{saved}");
        assert!(!serde_json::from_str::<Slide>(&saved).unwrap().words_hidden);
        assert_eq!(slide, before);
    }
}

#[cfg(test)]
mod arrangement_tests {
    use super::*;

    /// Verse 1 (two slides), Chorus (one), Verse 2 (one).
    fn song() -> Presentation {
        crate::parse_song_text("Song", "[Verse 1]\nA\n\nB\n\n[Chorus]\nC\n\n[Verse 2]\nD\n")
    }

    #[test]
    fn an_arrangement_plays_its_groups_in_its_order_and_repeats_them() {
        let mut song = song();
        assert_eq!(song.order(), [0, 1, 2, 3], "no arrangement: as written");
        let (v1, chorus, v2) = (song.groups[0].id, song.groups[1].id, song.groups[2].id);
        let mut arrangement = song.new_arrangement(|n| format!("Arrangement {n}"));
        assert_eq!(arrangement.groups, [v1, chorus, v2]);
        arrangement.groups = vec![v1, chorus, v2, chorus];
        song.arrangement = Some(arrangement.id);
        song.arrangements.push(arrangement);
        assert_eq!(song.order(), [0, 1, 2, 3, 2]);
        // A group the song no longer has is passed over.
        let without_v2 = song.without_slide(3).unwrap();
        assert_eq!(without_v2.order(), [0, 1, 2, 2]);
        // An arrangement with none of its groups left plays the song as written.
        song.arrangements[0].groups = vec![Uuid::new_v4()];
        assert_eq!(song.order(), [0, 1, 2, 3]);
        assert_eq!(song.new_arrangement(|n| format!("Arrangement {n}")).name, "Arrangement 2");
    }

    /// The song with an arrangement in use: Verse 1, Chorus ×3, Verse 2, Chorus.
    fn arranged() -> (Presentation, [Uuid; 3]) {
        let mut song = song();
        let ids = [song.groups[0].id, song.groups[1].id, song.groups[2].id];
        let [v1, chorus, v2] = ids;
        let arrangement = Arrangement {
            id: Uuid::new_v4(),
            name: "As sung".to_owned(),
            groups: vec![v1, chorus, chorus, chorus, v2, chorus],
            auto: false,
        };
        song.arrangement = Some(arrangement.id);
        song.arrangements.push(arrangement);
        (song, ids)
    }

    #[test]
    fn a_group_sung_several_times_running_is_one_piece_stored_as_the_group_listed_that_often() {
        let (song, [v1, chorus, v2]) = arranged();
        let arrangement = song.active_arrangement().unwrap();
        let runs: Vec<(Uuid, usize)> = arrangement.runs().iter().map(|run| (run.group, run.count)).collect();
        assert_eq!(runs, [(v1, 1), (chorus, 3), (v2, 1), (chorus, 1)]);
        // Saved and read back, it is still a plain list of groups.
        let saved = serde_json::to_string(&song).unwrap();
        assert!(
            saved.contains(&format!(
                "\"groups\":[\"{v1}\",\"{chorus}\",\"{chorus}\",\"{chorus}\",\"{v2}\",\"{chorus}\"]"
            ))
        );
        let read: Presentation = serde_json::from_str(&saved).unwrap();
        assert_eq!(read, song);
        assert_eq!(read.active_arrangement().unwrap().runs()[1].count, 3);
        // Once, ×4, More (up to 20).
        let mut changed = arrangement.clone();
        changed.set_times(1, 1);
        assert_eq!(changed.groups, [v1, chorus, v2, chorus]);
        changed.set_times(1, 4);
        assert_eq!(changed.groups.iter().filter(|g| **g == chorus).count(), 5);
        changed.set_times(1, 99);
        assert_eq!(changed.runs()[1].count, MOST_TIMES);
    }

    #[test]
    fn pieces_move_left_and_right_and_come_out_whole() {
        let (song, [v1, chorus, v2]) = arranged();
        let mut arrangement = song.active_arrangement().unwrap().clone();
        // The ending chorus to the front, before Verse 1.
        arrangement.move_run(5, 0, false);
        assert_eq!(arrangement.groups, [chorus, v1, chorus, chorus, chorus, v2]);
        // Verse 2 after the last piece.
        let mut arrangement = song.active_arrangement().unwrap().clone();
        arrangement.move_run(4, 5, true);
        assert_eq!(arrangement.groups, [v1, chorus, chorus, chorus, chorus, v2]);
        assert_eq!(arrangement.runs().len(), 3, "the two choruses meet, and are one piece ×4");
        let mut arrangement = song.active_arrangement().unwrap().clone();
        arrangement.remove_run(1);
        assert_eq!(arrangement.groups, [v1, v2, chorus]);
    }

    #[test]
    fn with_an_arrangement_the_slides_stand_in_the_order_sung_and_the_rest_wait_underneath() {
        let (mut song, [v1, chorus, _]) = arranged();
        let (sung, left_out) = song.sung().unwrap();
        let slides: Vec<usize> = sung.iter().map(|one| one.slide).collect();
        assert_eq!(slides, [0, 1, 2, 2, 2, 3, 2]);
        let again: Vec<bool> = sung.iter().map(|one| one.again).collect();
        assert_eq!(again, [false, false, false, true, true, false, true], "the same slide, sung again");
        assert_eq!(sung[4].step, 4);
        assert!(left_out.is_empty());
        // The chorus's second time through, and Verse 2.
        assert_eq!(song.pass_at(3), Some(Pass { run: 1, time: 2 }));
        assert_eq!(song.pass_at(5), Some(Pass { run: 2, time: 1 }));
        assert_eq!(song.run_steps(), [(0, 2), (2, 1), (5, 1), (6, 1)]);
        // Verse 2 left out: it waits underneath.
        song.arrangements[0].groups = vec![v1, chorus];
        let (sung, left_out) = song.sung().unwrap();
        assert_eq!(sung.len(), 3);
        assert_eq!(left_out, [3]);
        // As written: none of this.
        song.arrangement = None;
        assert_eq!(song.sung(), None);
    }

    #[test]
    fn splitting_a_group_or_reflowing_keeps_arrangements_whole() {
        let mut song = song();
        let (v1, chorus) = (song.groups[0].id, song.groups[1].id);
        let mut arrangement = song.new_arrangement(|n| format!("Arrangement {n}"));
        arrangement.groups = vec![v1, chorus, v1];
        song.arrangement = Some(arrangement.id);
        song.arrangements.push(arrangement);
        // Verse 1's second slide starts a new group: it is played after each Verse 1.
        let split = song.with_group_starting(1, "Pre-Chorus").unwrap();
        assert_eq!(split.order(), [0, 1, 2, 0, 1]);
        // A group added before the others in Reflow leaves the rest with their ids.
        let text = "[Intro]\nI\n\n[Verse 1]\nA\n\nB\n\n[Chorus]\nC\n\n[Verse 2]\nD\n";
        let reflowed = song.reflowed(text);
        assert_eq!(reflowed.groups[1].id, v1);
        assert_eq!(reflowed.groups[2].id, chorus);
        assert_eq!(reflowed.order(), [1, 2, 3, 1, 2]);
        assert_eq!(reflowed.arrangements, song.arrangements);
    }
}

#[cfg(test)]
mod ndi_name_tests {
    use super::*;

    #[test]
    fn an_ndi_name_splits_into_its_source_and_its_computer_even_when_the_computer_has_brackets() {
        assert_eq!(ndi_short_name("STREAM-PC (Camera 1)"), "Camera 1");
        assert_eq!(ndi_computer("STREAM-PC (Camera 1)"), Some("STREAM-PC"));
        assert_eq!(ndi_short_name("MacBook Pro (2) (Camera 1)"), "Camera 1");
        assert_eq!(ndi_computer("MacBook Pro (2) (Camera 1)"), Some("MacBook Pro (2)"));
        assert_eq!(ndi_short_name("plain"), "plain");
        assert_eq!(ndi_computer("plain"), None);
        // A source's own name may hold brackets: a streaming box names its stream by its number.
        let boxed = "SFT - CHURCH LIVESTREAM (#00 (A406250812044))";
        assert_eq!(ndi_short_name(boxed), "#00 (A406250812044)");
        assert_eq!(ndi_computer(boxed), Some("SFT - CHURCH LIVESTREAM"));
        // Brackets that don't close at the end, or open at the start, or with no space before them.
        for own in ["Cam (1) left", "(Camera 1)", "PC(Camera 1)", "PC (Cam) 2)"] {
            assert_eq!((ndi_short_name(own), ndi_computer(own)), (own, None), "{own}");
        }
    }

    #[test]
    fn a_capture_inputs_source_says_how_it_is_connected_its_name_and_which_device() {
        let source = capture_source("usb", "USB Capture HDMI (2)", r"\\?\usb#vid_2935&pid_0006#5&1#{e5323777}\global");
        let input = capture_input(&source).expect("a capture input");
        assert_eq!((input.how, input.name), ("usb", "USB Capture HDMI (2)"));
        assert_eq!(input.id, r"\\?\usb#vid_2935&pid_0006#5&1#{e5323777}\global");
        // Its name is its device's, whole, and it has no computer: it is on this one.
        assert_eq!((ndi_short_name(&source), ndi_computer(&source)), ("USB Capture HDMI (2)", None));
        // No NDI source is one, nor a mirrored screen's.
        for other in ["STREAM-PC (Camera 1)", "capture", "\u{1}mirror", ""] {
            assert_eq!(capture_input(other), None, "{other:?}");
        }
        // It survives being saved and read.
        let saved = serde_json::to_string(&NdiMedia { source: Some(source.clone()), muted: false }).unwrap();
        let read: NdiMedia = serde_json::from_str(&saved).unwrap();
        assert_eq!(read.source.as_deref(), Some(source.as_str()));
    }
    #[test]
    fn start_when_shown_is_one_start_action_for_the_timer_and_nothing_else() {
        let (timer, other) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut slide = Slide::new(Vec::new());
        slide.actions = vec![
            crate::ShowAction::Clear { what: crate::ClearWhat::Media },
            crate::ShowAction::Timer { id: timer, act: crate::TimerDo::Reset },
            crate::ShowAction::Timer { id: other, act: crate::TimerDo::Start },
        ];
        let before = slide.actions.clone();
        assert!(!slide.starts_timer(timer), "a Reset, or another timer's Start, is not its Start");
        assert!(slide.set_starts_timer(timer, true));
        assert!(!slide.set_starts_timer(timer, true), "asked twice, it is still one");
        let start = crate::ShowAction::Timer { id: timer, act: crate::TimerDo::Start };
        assert_eq!(slide.actions, [before.clone(), vec![start]].concat());
        assert!(slide.starts_timer(timer));
        assert!(slide.set_starts_timer(timer, false));
        assert_eq!(slide.actions, before, "exactly that action is taken off");
        assert!(!slide.set_starts_timer(timer, false));
    }

    #[test]
    fn start_when_shown_follows_the_box_to_another_timer_and_goes_with_the_box() {
        use crate::{ShowAction, TextLink, TimerDo, TimerFormat};
        let (first, second, loose) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let shows = |timer: Uuid| {
            let mut object = Object::text(Role::primary(), "[Timer]");
            object.link = Some(TextLink::Timer { id: Some(timer), format: TimerFormat::Automatic });
            object
        };
        let start = |timer: Uuid| ShowAction::Timer { id: timer, act: TimerDo::Start };
        let mut before = Slide::new(vec![shows(first)]);
        before.set_starts_timer(first, true);
        // A timer dragged onto the slide, which no box shows.
        before.set_starts_timer(loose, true);

        // The box shows another timer: that one is started instead.
        let mut changed = before.clone();
        changed.objects[0].link = Some(TextLink::Timer { id: Some(second), format: TimerFormat::Automatic });
        assert!(changed.follow_timer_boxes(&before));
        assert_eq!(changed.actions, [start(loose), start(second)]);

        // The box is deleted, or shows its own words again: its timer is no longer started.
        let mut deleted = before.clone();
        deleted.objects.clear();
        assert!(deleted.follow_timer_boxes(&before));
        assert_eq!(deleted.actions, [start(loose)]);
        let mut unlinked = before.clone();
        unlinked.objects[0].link = None;
        assert!(unlinked.follow_timer_boxes(&before));
        assert_eq!(unlinked.actions, [start(loose)]);
        // Or the first timer running, which is no timer of its own to start.
        let mut first_running = before.clone();
        first_running.objects[0].link = Some(TextLink::FIRST_TIMER);
        assert!(first_running.follow_timer_boxes(&before));
        assert_eq!(first_running.actions, [start(loose)]);
        assert!(!first_running.shows_timer(first));

        // Two boxes showed it and one is left: it is still started. Any other edit changes nothing.
        let mut two = before.clone();
        two.objects.push(shows(first));
        let mut one = two.clone();
        one.objects.remove(0);
        assert!(!one.follow_timer_boxes(&two));
        assert!(one.starts_timer(first));
        let mut moved = before.clone();
        moved.objects[0].opacity = 0.5;
        assert!(!moved.follow_timer_boxes(&before));
        assert_eq!(moved.actions, before.actions);
        // A box that never started its timer doesn't start the one it changes to.
        let mut quiet = Slide::new(vec![shows(first)]);
        let was = quiet.clone();
        quiet.objects[0].link = Some(TextLink::Timer { id: Some(second), format: TimerFormat::Automatic });
        assert!(!quiet.follow_timer_boxes(&was));
        assert!(quiet.actions.is_empty());
    }

    #[test]
    fn a_macro_is_tagged_to_a_slide_once() {
        let made = Uuid::from_u128(5);
        let mut slide = Slide::new(Vec::new());
        assert!(!slide.does_something());
        assert!(slide.add_macro(made));
        assert!(!slide.add_macro(made));
        assert_eq!(slide.macros, [made]);
        assert!(slide.does_something());
    }
}

#[cfg(test)]
mod shape_corner_tests {
    use super::*;

    fn shape_json(kind: &str) -> String {
        format!(r#"{{"id":"00000000-0000-0000-0000-000000000001","name":"Bar",{kind}}}"#)
    }

    fn read(kind: &str) -> Object {
        serde_json::from_str(&shape_json(kind)).unwrap()
    }

    #[test]
    fn a_shape_chosen_takes_the_place_of_its_own_outline() {
        let mut tag = read(r#""kind":"shape","shape":"rectangle","outline":{"paths":[{"path":"M0 0L1 0.5"}]}"#);
        assert!(tag.outline.is_some());
        assert_eq!(tag.corner(), None, "no corners to round");
        // The plain rectangle too, which its shape already says.
        tag.set_shape(Shape::Rectangle);
        assert_eq!((tag.outline.clone(), tag.corner()), (None, Some(0.0)));
        let mut words = Object::text(Role::primary(), "Words");
        let before = words.clone();
        words.set_shape(Shape::Star);
        assert_eq!(words, before);
    }

    /// The owner, 7 December: "used the round rectangle but coudnt make the edges sharp". A
    /// rounded rectangle's corner is saved with it, and a file from before it could be set says
    /// nothing and has the usual corner.
    #[test]
    fn a_corner_is_saved_with_its_shape_and_an_older_file_has_the_usual_one() {
        let old = read(r#""kind":"shape","shape":"rounded_rect""#);
        assert_eq!(old.kind, ObjectKind::Shape { shape: Shape::RoundedRect, corner: None });
        assert_eq!(old.kind.corner(), Some(Shape::CORNER_USUAL));
        // Nothing set writes nothing, so a file that hasn't changed is saved as it was.
        let saved = serde_json::to_value(&old).unwrap();
        assert_eq!(saved["shape"], "rounded_rect");
        assert!(saved.get("corner").is_none(), "{saved}");
        // A corner set comes back as it was saved.
        let mut round = old.clone();
        round.kind.set_corner(0.3);
        let saved = serde_json::to_string(&round).unwrap();
        assert!(saved.contains(r#""shape":"rounded_rect","corner":0.3"#), "{saved}");
        let back: Object = serde_json::from_str(&saved).unwrap();
        assert_eq!(back, round);
        assert_eq!(back.kind.corner(), Some(0.3));
        // A plain rectangle from an older file is still one, sharp.
        let plain = read(r#""kind":"shape","shape":"rectangle""#);
        assert_eq!(plain.kind, ObjectKind::Shape { shape: Shape::Rectangle, corner: None });
        assert_eq!(plain.kind.corner(), Some(0.0));
    }

    /// A picture from a file written before masks reads with none, and saves exactly as it was
    /// read: the same bytes, no `mask` or `corner`.
    #[test]
    fn a_picture_from_before_masks_has_none_and_saves_as_it_was() {
        let written = shape_json(r#""kind":"image","file":"cross.png","file_name":"Cross.png","fit":"fill""#);
        let object: Object = serde_json::from_str(&written).unwrap();
        assert_eq!(object.kind, ObjectKind::image("cross.png".into(), Some("Cross.png".into()), ImageFit::Fill));
        assert_eq!(object.kind.image_mask(), Some((ImageMask::None, 0.0)));
        let saved = serde_json::to_value(&object).unwrap();
        assert!(saved.get("mask").is_none() && saved.get("corner").is_none(), "{saved}");
        let again: Object = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(serde_json::to_value(&again).unwrap(), saved);
        // Nothing else has a mask.
        assert_eq!(Object::shape(Shape::RoundedRect).kind.image_mask(), None);
    }

    /// A circle or a rounded mask is saved with its picture and comes back as it was; only a
    /// rounded one keeps a corner, within its range.
    #[test]
    fn a_mask_is_saved_with_its_picture_and_read_back() {
        let mut face = Object::image("face.png".into(), "Face".into(), 300, 300);
        face.kind.set_image_mask(ImageMask::Circle, Some(0.3));
        let saved = serde_json::to_string(&face).unwrap();
        assert!(saved.contains(r#""mask":"circle""#) && !saved.contains("corner"), "{saved}");
        let back: Object = serde_json::from_str(&saved).unwrap();
        assert_eq!(back, face);
        assert_eq!(back.kind.image_mask(), Some((ImageMask::Circle, 0.0)));

        face.kind.set_image_mask(ImageMask::Rounded, Some(0.2));
        let saved = serde_json::to_string(&face).unwrap();
        assert!(saved.contains(r#""mask":"rounded","corner":0.2"#), "{saved}");
        let back: Object = serde_json::from_str(&saved).unwrap();
        assert_eq!(back.kind.image_mask(), Some((ImageMask::Rounded, 0.2)));
        // The usual corner when none is set; never past fully round, nor a corner that isn't a number.
        face.kind.set_image_mask(ImageMask::Rounded, None);
        assert_eq!(face.kind.image_mask(), Some((ImageMask::Rounded, Shape::CORNER_USUAL)));
        face.kind.set_image_mask(ImageMask::Rounded, Some(4.0));
        assert_eq!(face.kind.image_mask(), Some((ImageMask::Rounded, Shape::CORNER_MOST)));
        face.kind.set_image_mask(ImageMask::Rounded, Some(f32::NAN));
        assert_eq!(face.kind.image_mask(), Some((ImageMask::Rounded, Shape::CORNER_USUAL)));
        face.kind.set_image_mask(ImageMask::None, Some(0.2));
        assert_eq!(face.kind, ObjectKind::image("face.png".into(), None, ImageFit::Fit));
        // Setting a mask on another kind changes nothing.
        let mut bar = Object::shape(Shape::Rectangle);
        bar.kind.set_image_mask(ImageMask::Circle, None);
        assert_eq!(bar.kind, Object::shape(Shape::Rectangle).kind);
    }

    /// A file can't be trusted: a mask this version doesn't know (a newer one's) is none, so
    /// the slide still opens with the picture whole; a corner out of range is kept within it,
    /// and one beside a mask that isn't rounded is dropped.
    #[test]
    fn a_mask_from_a_file_is_read_with_care() {
        let read_kind = |kind: &str| read(&format!(r#""kind":"image","file":"a.png",{kind}"#)).kind;
        assert_eq!(read_kind(r#""mask":"star""#).image_mask(), Some((ImageMask::None, 0.0)));
        assert_eq!(read_kind(r#""mask":7"#).image_mask(), Some((ImageMask::None, 0.0)));
        assert_eq!(read_kind(r#""mask":null"#).image_mask(), Some((ImageMask::None, 0.0)));
        assert_eq!(read_kind(r#""mask":"rounded","corner":9.5"#).image_mask(), Some((ImageMask::Rounded, 0.5)));
        assert_eq!(read_kind(r#""mask":"rounded","corner":-1"#).image_mask(), Some((ImageMask::Rounded, 0.0)));
        let ObjectKind::Image { corner, .. } = read_kind(r#""mask":"circle","corner":0.3"#) else { panic!() };
        assert_eq!(corner, None);
    }

    #[test]
    fn sharp_is_the_plain_rectangle_and_rounder_the_rounded_one() {
        let mut bar = Object::shape(Shape::RoundedRect);
        // Sharp: the plain rectangle, which a version from before this draws sharp too.
        bar.kind.set_corner(0.0);
        assert_eq!(bar.kind, ObjectKind::Shape { shape: Shape::Rectangle, corner: None });
        // Rounder again: the rounded one, with its corner.
        bar.kind.set_corner(0.25);
        assert_eq!(bar.kind, ObjectKind::Shape { shape: Shape::RoundedRect, corner: Some(0.25) });
        // Never past ends fully round, never under sharp, and nothing that isn't a number.
        bar.kind.set_corner(3.0);
        assert_eq!(bar.kind.corner(), Some(Shape::CORNER_MOST));
        bar.kind.set_corner(f32::NAN);
        assert_eq!(bar.kind.corner(), Some(Shape::CORNER_MOST));
        bar.kind.set_corner(-1.0);
        assert_eq!(bar.kind, ObjectKind::Shape { shape: Shape::Rectangle, corner: None });
        // No other shape has a corner, and no other kind.
        let mut star = Object::shape(Shape::Star);
        star.kind.set_corner(0.3);
        assert_eq!(star.kind, ObjectKind::Shape { shape: Shape::Star, corner: None });
        assert_eq!(star.kind.corner(), None);
        assert_eq!(Object::text(Role::primary(), "Words").kind.corner(), None);
        // Another shape chosen forgets the corner; the same shape chosen again keeps it.
        let mut bar = Object::shape(Shape::RoundedRect);
        bar.kind.set_corner(0.4);
        bar.kind.set_shape(Shape::RoundedRect);
        assert_eq!(bar.kind.corner(), Some(0.4));
        bar.kind.set_shape(Shape::Ellipse);
        bar.kind.set_shape(Shape::RoundedRect);
        assert_eq!(bar.kind, ObjectKind::Shape { shape: Shape::RoundedRect, corner: None });
    }

    /// A file is not to be trusted: a corner out of range is brought within it, one that isn't
    /// a number or is on a shape with none is dropped, and a sharp rounded rectangle stays one.
    #[test]
    fn a_file_s_corner_is_made_sound() {
        let corner = |kind: &str| match read(kind).kind {
            ObjectKind::Shape { corner, .. } => corner,
            other => panic!("{other:?}"),
        };
        assert_eq!(corner(r#""kind":"shape","shape":"rounded_rect","corner":9.0"#), Some(Shape::CORNER_MOST));
        assert_eq!(corner(r#""kind":"shape","shape":"rounded_rect","corner":-2.0"#), Some(0.0));
        assert_eq!(corner(r#""kind":"shape","shape":"rounded_rect","corner":0.0"#), Some(0.0));
        assert_eq!(corner(r#""kind":"shape","shape":"rounded_rect","corner":null"#), None);
        assert_eq!(corner(r#""kind":"shape","shape":"rectangle","corner":0.3"#), None);
        assert_eq!(corner(r#""kind":"shape","shape":"star","corner":0.3"#), None);
    }

    /// The plain rectangle is offered first: it is the one most people want.
    #[test]
    fn the_plain_rectangle_is_the_first_shape() {
        assert_eq!(Shape::ALL[..2], [Shape::Rectangle, Shape::RoundedRect]);
        for shape in Shape::ALL {
            assert_eq!(Shape::ALL.iter().filter(|other| **other == shape).count(), 1, "{shape:?}");
        }
    }
}
