use std::borrow::Cow;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use uuid::Uuid;

use crate::types::{Object, ObjectKind, Rgba, Role, Slide};

/// A rectangle in slide units (the slide is 1920 x 1080).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlideRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    Left,
    Center,
    Right,
    /// Each line but the last stretched to fill the box's width.
    Justify,
}

/// Where the text sits between the top and bottom of its box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VAlign {
    Top,
    #[default]
    Middle,
    Bottom,
}

/// How the letters of the text are changed when it is drawn. The stored text is untouched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Caps {
    #[default]
    None,
    AllCaps,
    Lowercase,
    /// Each word capitalized, except short words such as "the" and "of" inside a line.
    TitleCase,
    /// Every word capitalized.
    StartCase,
}

/// Words left in lower case inside a line in title case.
pub(crate) const SMALL_WORDS: [&str; 16] =
    ["a", "an", "and", "as", "at", "but", "by", "for", "in", "nor", "of", "on", "or", "the", "to", "with"];

impl Caps {
    /// The text as it is drawn under this setting.
    pub fn apply<'a>(self, text: &'a str) -> std::borrow::Cow<'a, str> {
        match self {
            Caps::None => text.into(),
            Caps::AllCaps => text.to_uppercase().into(),
            Caps::Lowercase => text.to_lowercase().into(),
            Caps::StartCase => start_case(text).into(),
            Caps::TitleCase => text
                .split('\n')
                .map(|line| {
                    let started = start_case(line);
                    let mut first = true;
                    started
                        .split(' ')
                        .map(|word| {
                            let small = !first && SMALL_WORDS.contains(&word.to_lowercase().as_str());
                            first = first && word.is_empty();
                            if small { word.to_lowercase() } else { word.to_owned() }
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect::<Vec<_>>()
                .join("\n")
                .into(),
        }
    }
}

/// Every word with a capital first letter and the rest in lower case.
fn start_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut start = true;
    for c in text.chars() {
        if start && c.is_alphabetic() {
            out.extend(c.to_uppercase());
        } else {
            out.extend(c.to_lowercase());
        }
        // An apostrophe is inside a word: "don't" becomes "Don't", not "Don'T".
        start = !(c.is_alphanumeric() || c == '\'' || c == '\u{2019}');
    }
    out
}

/// What happens when the text is too big or too small for its box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scaling {
    /// Nothing: text that does not fit spills out of its box.
    None,
    /// Text that does not fit is made smaller until it does.
    #[default]
    TextDown,
    /// Text smaller than its box is made bigger until it fills it.
    TextUp,
    /// Both: the text always fills its box.
    TextUpOrDown,
    /// The text stays its size and the box grows or shrinks to fit it, about its middle.
    ContainerUpOrDown,
}

/// A change made to the text's lines when it is drawn. The stored text is untouched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineTransform {
    #[default]
    None,
    /// All the lines are run together into one, which wraps where it must.
    RemoveLineReturns,
    /// Each line break becomes " / ", so a verse reads on one line.
    ReplaceLineReturns,
    OneWordPerLine,
    OneCharacterPerLine,
}

impl LineTransform {
    /// The text as it is drawn under this setting.
    pub fn apply<'a>(self, text: &'a str) -> std::borrow::Cow<'a, str> {
        match self {
            LineTransform::None => text.into(),
            LineTransform::RemoveLineReturns => text.split_whitespace().collect::<Vec<_>>().join(" ").into(),
            LineTransform::ReplaceLineReturns => {
                text.lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" / ").into()
            }
            LineTransform::OneWordPerLine => text.split_whitespace().collect::<Vec<_>>().join("\n").into(),
            LineTransform::OneCharacterPerLine => {
                let letters: Vec<String> = text.chars().filter(|c| !c.is_whitespace()).map(String::from).collect();
                letters.join("\n").into()
            }
        }
    }
}

/// How a gradient runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GradientKind {
    /// No gradient: one colour.
    #[default]
    None,
    /// From one side to the other, at an angle.
    Linear,
    /// From the middle out.
    Radial,
}

impl GradientKind {
    pub const ALL: [GradientKind; 3] = [GradientKind::None, GradientKind::Linear, GradientKind::Radial];

    pub fn name(self) -> &'static str {
        match self {
            GradientKind::None => "Color",
            GradientKind::Linear => "Linear Gradient",
            GradientKind::Radial => "Radial Gradient",
        }
    }
}

/// A fill that runs from its colour to another: across, at an angle, or from the middle out.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gradient {
    #[serde(default)]
    pub kind: GradientKind,
    /// The colour it runs to.
    #[serde(default = "black")]
    pub to: Rgba,
    /// For a linear gradient, the way it runs, in degrees: 0 left to right, 90 top to bottom.
    #[serde(default)]
    pub angle: f32,
}

impl Default for Gradient {
    fn default() -> Gradient {
        Gradient { kind: GradientKind::None, to: Rgba::BLACK, angle: 90.0 }
    }
}

fn black() -> Rgba {
    Rgba::BLACK
}

impl Gradient {
    pub fn on(&self) -> bool {
        self.kind != GradientKind::None
    }
}

/// A colour behind text: behind each line on its own, or across the box's whole width.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LineFill {
    pub on: bool,
    pub color: Rgba,
    /// Each line's band goes from one side of the box to the other, not just under its words.
    #[serde(default)]
    pub full_width: bool,
}

impl Default for LineFill {
    fn default() -> LineFill {
        LineFill { on: false, color: Rgba { r: 0, g: 0, b: 0, a: 170 }, full_width: false }
    }
}

/// Text that keeps moving through its box, as a ticker does, and which way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scroll {
    #[default]
    None,
    Left,
    Right,
    Up,
    Down,
}

impl Scroll {
    /// The ways text can move, in the order the inspector shows them.
    pub const WAYS: [Scroll; 4] = [Scroll::Left, Scroll::Right, Scroll::Up, Scroll::Down];

    /// True for text moving sideways, which runs on one line.
    pub fn sideways(self) -> bool {
        matches!(self, Scroll::Left | Scroll::Right)
    }
}

/// Marks put before each line of a box's text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListStyle {
    #[default]
    None,
    /// A bullet before each line.
    Bullets,
    /// 1., 2., 3. before the lines.
    Numbers,
}

impl ListStyle {
    pub const ALL: [ListStyle; 3] = [ListStyle::None, ListStyle::Bullets, ListStyle::Numbers];

    pub fn name(self) -> &'static str {
        match self {
            ListStyle::None => "None",
            ListStyle::Bullets => "Bullets",
            ListStyle::Numbers => "Numbers",
        }
    }

    /// The text with each line that has words on it marked.
    pub fn apply<'a>(self, text: &'a str) -> std::borrow::Cow<'a, str> {
        let mark = |number: usize| match self {
            ListStyle::None => String::new(),
            ListStyle::Bullets => "•  ".to_owned(),
            ListStyle::Numbers => format!("{number}.  "),
        };
        if self == ListStyle::None {
            return text.into();
        }
        let mut number = 0;
        text.lines()
            .map(|line| {
                if line.trim().is_empty() {
                    return line.to_owned();
                }
                number += 1;
                format!("{}{}", mark(number), line.trim_start())
            })
            .collect::<Vec<_>>()
            .join("\n")
            .into()
    }
}

impl BoxStyle {
    /// Makes the same change to this look as was made between `before` and `after`: whatever
    /// differs between those two is copied from `after`; the rest of this look is left alone.
    /// Its role, name and place are never touched.
    pub fn follow_change(&mut self, before: &BoxStyle, after: &BoxStyle) {
        macro_rules! follow {
            ($($field:ident),*) => {
                $(if before.$field != after.$field {
                    self.$field = after.$field.clone();
                })*
            };
        }
        follow!(
            font_family,
            weight,
            italic,
            size,
            fill,
            align,
            outline_width,
            outline_color,
            shadow,
            shadow_look,
            valign,
            caps,
            underline,
            strike,
            scaling,
            line_transform,
            line_height,
            letter_spacing,
            margins,
            line_fill,
            list,
            scroll,
            paragraph_spacing,
            baseline,
            gradient
        );
        self.min_size = self.min_size.min(self.size);
    }

    /// What the box is called: its own name if it has one, otherwise its role's.
    pub fn label(&self) -> String {
        self.name.clone().unwrap_or_else(|| self.role.label())
    }
}

/// A soft shadow behind text.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shadow {
    pub color: Rgba,
    /// From 0 (invisible) to 1 (solid).
    pub opacity: f32,
    /// The direction the shadow falls in, in degrees, counted anticlockwise from the right:
    /// 315 is down and to the right.
    pub angle: f32,
    /// How far the shadow falls, in slide units.
    pub offset: f32,
    /// How far the shadow spreads, in slide units.
    pub blur: f32,
}

impl Default for Shadow {
    fn default() -> Shadow {
        Shadow { color: Rgba::BLACK, opacity: 0.5, angle: 315.0, offset: 10.0, blur: 15.0 }
    }
}

/// The shadow under the built-in theme's words: black, falling straight down (270 degrees) by 4
/// slide units, spread 18. The shadow is strongest around the letters' edges, so the default
/// uses a lower opacity to keep their outline quiet on dark, bright and busy pictures.
const BUILTIN_SHADOW: Shadow = Shadow { color: Rgba::BLACK, opacity: 0.3, angle: 270.0, offset: 4.0, blur: 18.0 };

/// The typeface slides are set in unless a theme or a slide names another: SoftPresenter Sans,
/// which the program carries inside it, so every computer has it. A saved theme always names
/// its font, so changing this changes only themes made from now on.
pub const DEFAULT_FONT_FAMILY: &str = "SoftPresenter Sans";

/// How the text box with one role is placed and drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoxStyle {
    pub role: Role,
    /// What the box is called in lists and menus, when it has been given a name of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub rect: SlideRect,
    pub font_family: String,
    pub weight: u16,
    pub italic: bool,
    /// Font size in slide units.
    pub size: f32,
    /// Text that does not fit is shrunk no further than this.
    pub min_size: f32,
    pub fill: Rgba,
    /// A colour behind the whole box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Rgba>,
    /// The box's background running to a second colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_gradient: Option<Gradient>,
    pub align: Align,
    pub outline_width: f32,
    pub outline_color: Rgba,
    pub shadow: bool,
    pub shadow_look: Shadow,
    pub valign: VAlign,
    pub caps: Caps,
    pub underline: bool,
    pub strike: bool,
    #[serde(default)]
    pub scaling: Scaling,
    #[serde(default)]
    pub line_transform: LineTransform,
    /// The distance from one line to the next, as a multiple of the font size.
    #[serde(default = "usual_line_height")]
    pub line_height: f32,
    /// Extra room between letters, in slide units at the box's font size.
    #[serde(default)]
    pub letter_spacing: f32,
    /// Room kept clear inside the box's edges, in slide units: left, top, right, bottom.
    #[serde(default)]
    pub margins: [f32; 4],
    /// A colour behind the text's lines.
    #[serde(default)]
    pub line_fill: LineFill,
    /// Bullets or numbers before the lines.
    #[serde(default)]
    pub list: ListStyle,
    /// Text that keeps moving through the box, and which way.
    #[serde(default)]
    pub scroll: Scroll,
    /// Extra space after each paragraph (each line break typed in the text), in slide units.
    #[serde(default)]
    pub paragraph_spacing: f32,
    /// How far the text is raised from where it would sit, in slide units (lowered if negative).
    #[serde(default)]
    pub baseline: f32,
    /// The text's colour running to another.
    #[serde(default)]
    pub gradient: Gradient,
}

/// The distance from one line to the next that text has unless it is given another.
pub const LINE_HEIGHT: f32 = 1.25;

fn usual_line_height() -> f32 {
    LINE_HEIGHT
}

/// One layout of a theme: a set of named boxes, each with its place and its look, and any other
/// objects (shapes, pictures, videos, linked text, fixed text) drawn behind the words on every slide that uses
/// it, or in front of them. A slide is drawn with one template.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThemeTemplate {
    /// Stays the same when the template is renamed. Slides that ask for a template name it by this.
    pub id: Uuid,
    pub name: String,
    pub boxes: Vec<BoxStyle>,
    /// Shapes, pictures, videos and linked text, in order from the back, behind the slide's own
    /// objects (but for those `in_front` names). A text object here is linked text, filled in
    /// for each slide drawn with it (the time, the song's title…), or fixed text: words typed
    /// into the template itself, the same on every slide drawn with it
    /// ([`ThemeTemplate::is_fixed_text`]). Either carries its whole look, and no slide's words
    /// ever go in it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<Object>,
    /// Which of `objects` are drawn in front of the slide's words instead of behind them, by
    /// their ids: those the Theme Editor's Objects list has above the text boxes. Empty, as in
    /// themes from before, every one is behind the words; an id no object has is passed over.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub in_front: Vec<Uuid>,
    /// Whether a song's slide may be drawn with it: among these, the theme picks the one that
    /// suits what is on the slide. Every template is, until it is told otherwise.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub songs: bool,
    /// Whether Bible slides are drawn with it. One template of a theme at most.
    #[serde(default, skip_serializing_if = "is_false")]
    pub bible: bool,
    /// Skips the theme's background and supplies a default look for a slide's own text.
    #[serde(default, skip_serializing_if = "is_false")]
    pub free_form: bool,
}

fn yes() -> bool {
    true
}

fn is_true(value: &bool) -> bool {
    *value
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// What a Bible slide names as its template: not one template but the Bible template of
/// whichever theme draws it, so each screen's theme can lay Bible slides out its own way.
pub const BIBLE_TEMPLATE: Uuid = Uuid::from_u128(0xb1b1_7e3d);

/// The id of the theme the app starts with ([`Theme::builtin`]), and the name it gives it (in
/// English: the app shows it in its own language while the theme keeps this name).
pub const BUILTIN_THEME: (Uuid, &str) = (Uuid::nil(), "Built-in");

/// The ids and English names of the built-in theme's templates. Copies keep the ids.
pub const BUILTIN_TEMPLATES: [(Uuid, &str); 4] = [
    (Uuid::from_u128(1), "Two languages"),
    (Uuid::from_u128(2), "One language"),
    (BUILTIN_BIBLE_TEMPLATE, "Bible"),
    (BLANK_TEMPLATE_ID, "Blank"),
];

const BLANK_TEMPLATE_ID: Uuid = Uuid::from_u128(4);

static BLANK_TEMPLATE: LazyLock<ThemeTemplate> = LazyLock::new(|| ThemeTemplate {
    id: BLANK_TEMPLATE_ID,
    name: BUILTIN_TEMPLATES[3].1.to_owned(),
    boxes: Vec::new(),
    objects: Vec::new(),
    in_front: Vec::new(),
    songs: false,
    bible: false,
    free_form: true,
});

/// The id of the Bible template the built-in theme comes with.
const BUILTIN_BIBLE_TEMPLATE: Uuid = Uuid::from_u128(3);

/// The id of the built-in theme Bible slides start with ([`Theme::builtin_bible`]).
pub const BIBLE_THEME_ID: Uuid = Uuid::from_u128(0xb1b1);

/// The id of the theme a screen for the stream is drawn with ([`Theme::builtin_stream`]), and the
/// name it is given (in English, as [`BUILTIN_THEME`]'s). One id, so a second stream screen uses
/// the theme the first one brought, as the church has changed it.
pub const STREAM_THEME: (Uuid, &str) = (Uuid::from_u128(0x57_2ea3), "Over the camera");

/// The ids and English names of that theme's templates, named as the built-in theme's are. The
/// ids are its own: a slide that names one of the main theme's templates gets, on the stream, the
/// one that suits it.
pub const STREAM_TEMPLATES: [(Uuid, &str); 3] = [
    (Uuid::from_u128(0x57_2ea3_0001), BUILTIN_TEMPLATES[0].1),
    (Uuid::from_u128(0x57_2ea3_0002), BUILTIN_TEMPLATES[1].1),
    (Uuid::from_u128(0x57_2ea3_0003), BUILTIN_TEMPLATES[2].1),
];

/// A theme: any number of templates, and a colour behind them all.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "ThemeOnDisk")]
pub struct Theme {
    /// Stays the same when the theme is renamed; its file is named by it.
    pub id: Uuid,
    pub name: String,
    /// At least one. The first is the one used when nothing else decides. These are the usual
    /// templates; a version's are kept with the version.
    pub templates: Vec<ThemeTemplate>,
    /// The colour behind everything on a slide. `None` is black.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Rgba>,
    /// A picture behind every slide drawn with the theme, while no media is showing: a name in
    /// the app's Images folder, or a whole path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_picture: Option<String>,
    /// The source filename of the background picture, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_picture_name: Option<String>,
    /// Other sets of templates, each used while its version is on (the offering, say).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub versions: Vec<ThemeVersion>,
    /// How the end of a song's mark looks on slides drawn with the theme. A theme that never
    /// chose one has the look the mark always had, and its file says nothing of it.
    #[serde(default, skip_serializing_if = "EndLook::is_usual")]
    pub end_look: EndLook,
}

/// Which mark ends a song: one of seven, in their order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EndMark {
    #[default]
    Star,
    Dash,
    Degree,
    Bullet,
    Dot,
    SmallSquare,
    Square,
}

impl EndMark {
    pub const ALL: [EndMark; 7] = [
        EndMark::Star,
        EndMark::Dash,
        EndMark::Degree,
        EndMark::Bullet,
        EndMark::Dot,
        EndMark::SmallSquare,
        EndMark::Square,
    ];

    /// The mark itself, which is also its name in a theme's file.
    pub fn glyph(self) -> char {
        match self {
            EndMark::Star => '*',
            EndMark::Dash => '-',
            EndMark::Degree => '\u{b0}',
            EndMark::Bullet => '\u{2022}',
            EndMark::Dot => '\u{25cf}',
            EndMark::SmallSquare => '\u{25aa}',
            EndMark::Square => '\u{25a0}',
        }
    }

    /// The mark as it is drawn: three of it, kept together and apart by four no-break spaces.
    pub fn text(self) -> String {
        let between = "\u{a0}".repeat(4);
        [self.glyph().to_string(), self.glyph().to_string(), self.glyph().to_string()].join(&between)
    }
}

/// Where the end of a song's mark goes on the slide.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EndPlace {
    /// Half a line under the lowest words' last line.
    #[default]
    Under,
    /// As low as it may go: 3% above the slide's bottom, or just over the copyright line.
    Bottom,
}

/// Under which words the end of a song's mark goes, on a last slide with the song's words in
/// two languages (the main language's box and the translation's), when it goes under the last
/// line ([`EndPlace::Under`]). A slide in one language has one mark either way, and so does a
/// mark at the bottom of the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EndUnder {
    /// A mark under each language's words, each in the look and size of the words it is under.
    #[default]
    EachLanguage,
    /// One mark, under the lowest words: the mark as it was before there was a choice.
    LastWords,
}

/// How the end of a song's mark looks, which is a theme's to say: which mark, its size beside
/// the words', its colour (the words' own unless one is chosen), its place, and on a slide in two
/// languages whether each language's words get one. The mark always takes the words' face,
/// outline and shadow. As it comes, it is the mark as it always was: three stars at 80% of the
/// words' size, in their colour, under the last line; under each language's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndLook {
    pub mark: EndMark,
    /// A whole percentage of the size of the words it follows, from 40 to 160 in steps of 10.
    pub size: u16,
    pub colour: Option<Rgba>,
    pub place: EndPlace,
    pub under: EndUnder,
}

impl Default for EndLook {
    fn default() -> EndLook {
        EndLook {
            mark: EndMark::Star,
            size: EndLook::USUAL_SIZE,
            colour: None,
            place: EndPlace::Under,
            under: EndUnder::EachLanguage,
        }
    }
}

impl EndLook {
    pub const USUAL_SIZE: u16 = 80;
    pub const SMALLEST: u16 = 40;
    pub const LARGEST: u16 = 160;
    pub const STEP: u16 = 10;

    /// Whether it is the look a theme has as it comes, which its file leaves out.
    pub fn is_usual(&self) -> bool {
        *self == EndLook::default()
    }

    /// The look one step smaller (`bigger` false) or bigger, never past the smallest or largest.
    pub fn stepped(self, bigger: bool) -> EndLook {
        let size = if bigger { self.size + EndLook::STEP } else { self.size.saturating_sub(EndLook::STEP) };
        EndLook { size: size.clamp(EndLook::SMALLEST, EndLook::LARGEST), ..self }
    }

    /// The look as a theme's file has it, taking what can be read: a mark this copy doesn't
    /// know, a size that is no number, a colour, a place or an "under" that can't be read each
    /// fall back to the usual one, and a size out of range or between steps goes to the nearest
    /// step. A file from before there was an "under" says nothing of it, and has a mark under
    /// each language's words. A theme's file is read as one, so a look that failed to read would
    /// lose the whole theme.
    fn read(saved: &serde_json::Value) -> EndLook {
        let usual = EndLook::default();
        let mark = saved
            .get("mark")
            .and_then(serde_json::Value::as_str)
            .and_then(|name| EndMark::ALL.into_iter().find(|mark| mark.glyph().to_string() == name))
            .unwrap_or(usual.mark);
        let size = saved.get("size").and_then(serde_json::Value::as_f64).filter(|size| size.is_finite()).map_or(
            usual.size,
            |size| {
                let (least, most, step) =
                    (f64::from(EndLook::SMALLEST), f64::from(EndLook::LARGEST), f64::from(EndLook::STEP));
                ((size.clamp(least, most) / step).round() * step) as u16
            },
        );
        let colour = saved.get("colour").and_then(|colour| Rgba::deserialize(colour).ok());
        let place = match saved.get("place").and_then(serde_json::Value::as_str) {
            Some("bottom") => EndPlace::Bottom,
            _ => EndPlace::Under,
        };
        let under = match saved.get("under").and_then(serde_json::Value::as_str) {
            Some("last") => EndUnder::LastWords,
            _ => EndUnder::EachLanguage,
        };
        EndLook { mark, size, colour, place, under }
    }
}

impl Serialize for EndLook {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Saved {
            mark: String,
            size: u16,
            #[serde(skip_serializing_if = "Option::is_none")]
            colour: Option<Rgba>,
            place: &'static str,
            // Said only when it is not the usual (a mark under each language's words), so a
            // file of a look chosen before there was a choice stays as it was.
            #[serde(skip_serializing_if = "Option::is_none")]
            under: Option<&'static str>,
        }
        let place = match self.place {
            EndPlace::Under => "under",
            EndPlace::Bottom => "bottom",
        };
        let under = match self.under {
            EndUnder::EachLanguage => None,
            EndUnder::LastWords => Some("last"),
        };
        Saved { mark: self.mark.glyph().to_string(), size: self.size, colour: self.colour, place, under }.serialize(to)
    }
}

impl<'de> Deserialize<'de> for EndLook {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<EndLook, D::Error> {
        Ok(EndLook::read(&serde_json::Value::deserialize(from)?))
    }
}

/// A version as the screens are switched to it: a name shared by every theme that has a
/// version of that name, and an id that stays the same when it is renamed. A theme has it while
/// it keeps templates for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub id: Uuid,
    pub name: String,
}

/// A theme's templates for one version: used in place of the usual ones, on every screen with
/// the theme, while the version is on. A kind of slide (songs or Bible) it has no template for
/// keeps the usual look; words with no box in its template are left off.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThemeVersion {
    pub id: Uuid,
    pub name: String,
    /// At least one: a version whose last template goes leaves the theme.
    pub templates: Vec<ThemeTemplate>,
}

/// Every version any of these themes has, once each, in the themes' order; a name is the one
/// the first theme with it gives.
pub fn all_versions(themes: &[Theme]) -> Vec<Version> {
    let mut all: Vec<Version> = Vec::new();
    for version in themes.iter().flat_map(|theme| &theme.versions) {
        if !all.iter().any(|have| have.id == version.id) {
            all.push(Version { id: version.id, name: version.name.clone() });
        }
    }
    all
}

/// A theme as its file has it. Files written before themes had free templates hold one set
/// of boxes and a second place for the main box; those become two templates.
#[derive(Deserialize)]
struct ThemeOnDisk {
    #[serde(default)]
    id: Uuid,
    name: String,
    #[serde(default)]
    templates: Vec<ThemeTemplate>,
    #[serde(default)]
    background: Option<Rgba>,
    #[serde(default)]
    background_picture: Option<String>,
    #[serde(default)]
    background_picture_name: Option<String>,
    #[serde(default)]
    boxes: Vec<BoxStyle>,
    #[serde(default)]
    solo_primary: Option<SlideRect>,
    #[serde(default)]
    template_names: [Option<String>; 2],
    #[serde(default)]
    versions: Vec<ThemeVersion>,
    #[serde(default)]
    end_look: EndLook,
}

impl From<ThemeOnDisk> for Theme {
    fn from(file: ThemeOnDisk) -> Theme {
        let mut templates = file.templates;
        if templates.is_empty() && !file.boxes.is_empty() {
            let [first, second] = file.template_names;
            let alone: Vec<BoxStyle> = file
                .boxes
                .iter()
                .filter(|style| style.role != Role::translation())
                .map(|style| match file.solo_primary {
                    Some(place) if style.role == Role::primary() => BoxStyle { rect: place, ..style.clone() },
                    _ => style.clone(),
                })
                .collect();
            // The two get ids made from the theme's, so they are the same at every start
            // until the theme is next saved, and what points at them still finds them.
            let made = |n: u128| Uuid::from_u128(file.id.as_u128() ^ n);
            templates = vec![
                ThemeTemplate {
                    id: made(1),
                    name: first.unwrap_or_else(|| "Two languages".to_owned()),
                    boxes: file.boxes,
                    objects: Vec::new(),
                    in_front: Vec::new(),
                    songs: true,
                    bible: false,
                    free_form: false,
                },
                ThemeTemplate {
                    id: made(2),
                    name: second.unwrap_or_else(|| "One language".to_owned()),
                    boxes: alone,
                    objects: Vec::new(),
                    in_front: Vec::new(),
                    songs: true,
                    bible: false,
                    free_form: false,
                },
            ];
        }
        let mut theme = Theme {
            id: file.id,
            name: file.name,
            templates,
            background: file.background,
            background_picture_name: file.background_picture.as_ref().and(file.background_picture_name),
            background_picture: file.background_picture,
            // A version left with no templates is not one the theme has.
            versions: file.versions.into_iter().filter(|version| !version.templates.is_empty()).collect(),
            end_look: file.end_look,
        };
        theme.all_templates_mut().for_each(mend_main_box);
        theme
    }
}

/// The role the Theme Editor once gave a box named "Main" (made from its name), unlike the
/// role of the main words' own box, [`Role::primary`].
const MADE_FROM_MAIN: &str = "main";

/// A template the Theme Editor left with a box named "Main" in place of its Main box gets that
/// box back as its Main box. Such a box (pasted while the Main box was there, which was then
/// deleted) was given a role of its own made from its name, `main`, which the app puts no words
/// in: a version drawn with the template left a song's main words off the screen, though the
/// previews showed them. Only a template with no Main box and one box of that role is changed,
/// and only that box's role; any other role of a template's own stays as it is. A template
/// Bible slides are drawn with is never changed: the Bible page keeps, by role, the box each
/// translation's words go in, so one kept for `main` would find no box and its verse would go.
/// A box named "Translation" or "Reference" always took the app's own role (made from its name,
/// it is the same), so nothing of theirs needs mending.
fn mend_main_box(template: &mut ThemeTemplate) {
    if template.bible || template.style_for(&Role::primary()).is_some() {
        return;
    }
    let mut named_main = template.boxes.iter_mut().filter(|style| style.role.0 == MADE_FROM_MAIN);
    if let (Some(style), None) = (named_main.next(), named_main.next()) {
        style.role = Role::primary();
    }
}

const THEME_FORMAT: &str = "softpresenter-theme";
/// What themes saved before the project was renamed say they are; they still open.
const OLD_THEME_FORMAT: &str = "presentercraft-theme";
/// The newest theme file version this code reads and the one it writes.
pub const THEME_VERSION: u32 = 2;

#[derive(Serialize)]
struct ThemeFileOut<'a> {
    format: &'a str,
    version: u32,
    theme: &'a Theme,
}

#[derive(Deserialize)]
struct ThemeFileIn {
    theme: Theme,
}

/// A role made from a box's name: lower case, with anything but letters and digits as dashes.
fn role_from_name(name: &str) -> Role {
    let mut slug = String::new();
    for c in name.trim().chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    Role(if slug.is_empty() { "box".to_owned() } else { slug.to_owned() })
}

/// Whether the app puts words with this role on slides itself (a song's or a passage's words,
/// their translation and their references), unlike a role a box added in the editor takes.
fn made_by_the_app(role: &Role) -> bool {
    [Role::primary(), Role::translation(), Role::reference(), Role::translation_reference()].contains(role)
}

/// A slide without the words of the roles `left_out`: only those put in a box by their role go
/// (an object with a place of its own stays). The same slide, unchanged, when nothing goes.
fn without<'a>(slide: &'a Slide, left_out: &[Role]) -> Cow<'a, Slide> {
    let goes =
        |object: &Object| object.frame.is_none() && object.role.as_ref().is_some_and(|role| left_out.contains(role));
    if !slide.objects.iter().any(goes) {
        return Cow::Borrowed(slide);
    }
    let mut shown = slide.clone();
    shown.objects.retain(|object| !goes(object));
    Cow::Owned(shown)
}

/// Where a box with no place of its own goes: the middle of the slide.
const MIDDLE: SlideRect = SlideRect { x: 120.0, y: 240.0, w: 1680.0, h: 600.0 };

/// Of these templates, the one that suits a slide best: the first that has a box for every role
/// on it and no language box it leaves empty. Blank is picked by hand unless assigned a use
/// or it is the only choice.
fn best_fit<'a>(candidates: impl Iterator<Item = &'a ThemeTemplate>, slide: &Slide) -> Option<&'a ThemeTemplate> {
    let on_slide: Vec<&Role> = slide.objects.iter().filter_map(|o| o.role.as_ref()).collect();
    let languages = [Role::primary(), Role::translation()];
    candidates.min_by_key(|template| {
        let missing = on_slide.iter().filter(|role| template.style_for(role).is_none()).count();
        let unused =
            languages.iter().filter(|role| template.style_for(role).is_some() && !on_slide.contains(role)).count();
        (template.free_form && !template.songs && !template.bible, missing, unused)
    })
}

impl ThemeTemplate {
    pub fn style_for(&self, role: &Role) -> Option<&BoxStyle> {
        self.boxes.iter().find(|b| &b.role == role)
    }

    /// The box an object with this role is drawn as: the box with that role, or the main
    /// language's box if it has no role or one the template does not know. A template with no
    /// Main box (one whose Main box was deleted, and another added) gives the first box made for
    /// no words the app puts in (one a person added), so the main words go there and not over
    /// the translation or the reference; failing that, the first box. Words with a role the
    /// template has no box for are drawn there only when no other words on the slide have that
    /// box ([`ThemeTemplate::shown`]); those with a place of their own take its look.
    pub fn box_for(&self, role: Option<&Role>) -> Option<&BoxStyle> {
        role.and_then(|role| self.style_for(role))
            .or_else(|| self.style_for(&Role::primary()))
            .or_else(|| self.boxes.iter().find(|style| !made_by_the_app(&style.role)))
            .or(self.boxes.first())
    }

    /// The look a text object is drawn with: its box's look with the object's own settings
    /// put over it.
    pub fn text_style(&self, role: Option<&Role>, own: &TextStyle) -> Option<BoxStyle> {
        // Words with no role (a text box a person added, a template's fixed text) are drawn
        // though the template has no box at all: there is no box they are waiting for.
        let plain = || (self.free_form || role.is_none()).then(|| LazyLock::force(&FREE_FORM_TEXT));
        let base = self.box_for(role).or_else(plain)?;
        Some(own.over(base))
    }

    /// Whether an object is fixed text: a text object with no role, which a template keeps
    /// among its `objects` with its own words. A text object with a role is a box for a slide's
    /// words, and keeps none.
    /// Linked text (a clock, the song's title…) is not fixed text: it shows what its link says,
    /// not typed words.
    pub fn is_fixed_text(object: &Object) -> bool {
        object.role.is_none() && object.link.is_none() && matches!(object.kind, ObjectKind::Text { .. })
    }

    /// What a new text box of this template holds, in order of choice: the main words, then
    /// the verse's reference on a Bible template. With no role free the box holds fixed text.
    pub fn new_box_roles(&self) -> impl Iterator<Item = Role> {
        std::iter::once(Role::primary()).chain(self.bible.then(Role::reference))
    }

    /// The base look of an object, including a layout's linked text on a layout with no boxes
    /// for words.
    pub fn object_text_base(&self, object: &Object) -> Option<BoxStyle> {
        self.text_style(object.role.as_ref(), &TextStyle::default())
            .or_else(|| object.is_linked_text().then(|| (*FREE_FORM_TEXT).clone()))
    }

    /// Where an object with this role sits when it has no place of its own.
    pub fn place_for(&self, role: Option<&Role>) -> SlideRect {
        self.box_for(role).map_or(MIDDLE, |style| style.rect)
    }

    /// Of the roles in use (those of a slide's words, say), the ones this template leaves off
    /// the screen, each once, in their order: those it has no box for whose words would fall
    /// into a box other words have ([`ThemeTemplate::box_for`]). Words go in the box made for
    /// them, never over another's. Words with no box of their own whose box is free are drawn
    /// there, the main words first: under a template whose Main box was replaced, they go in
    /// the box that took its place, and so under a plain one whose only box has a name of its
    /// own (a lower third made with a text box of the person's own, GitHub #3): the main words
    /// go there and their translation, which would fall in the same box over them, is left out.
    /// A template with no boxes at all leaves nothing out, as before (it draws no such words).
    /// Blank has no fallback box for role-based words, so it leaves all those roles out.
    pub fn roles_left_out<'a>(&self, in_use: impl IntoIterator<Item = &'a Role>) -> Vec<Role> {
        let in_use: Vec<&Role> = in_use.into_iter().collect();
        if self.free_form && self.boxes.is_empty() {
            let mut left_out = Vec::new();
            for role in in_use {
                if !left_out.contains(role) {
                    left_out.push(role.clone());
                }
            }
            return left_out;
        }
        if self.boxes.is_empty() {
            return Vec::new();
        }
        let place = |style: &BoxStyle| self.boxes.iter().position(|have| std::ptr::eq(have, style));
        let mut taken: Vec<usize> = in_use.iter().filter_map(|role| self.style_for(role)).filter_map(place).collect();
        let mut homeless: Vec<&Role> = Vec::new();
        for role in in_use {
            if self.style_for(role).is_none() && !homeless.contains(&role) {
                homeless.push(role);
            }
        }
        // The main words take a free box before any other words do.
        let mut claiming = homeless.clone();
        claiming.sort_by_key(|role| **role != Role::primary());
        let mut left_out: Vec<&Role> = Vec::new();
        for role in claiming {
            match self.box_for(Some(role)).and_then(place) {
                Some(free) if !taken.contains(&free) => taken.push(free),
                _ => left_out.push(role),
            }
        }
        homeless.into_iter().filter(|role| left_out.contains(role)).cloned().collect()
    }

    /// A slide as a screen drawn with this template shows it: without the words it has no box
    /// for ([`ThemeTemplate::roles_left_out`]), which would otherwise be drawn in another box,
    /// over its words. Only an object put in a box by its role goes: one with no role (a text
    /// box a person added to the slide) or with a place of its own (a box moved on the slide, a
    /// prop, a message) stays, as it always was. The same slide, unchanged, on nearly every
    /// slide: when nothing goes.
    pub fn shown<'a>(&self, slide: &'a Slide) -> Cow<'a, Slide> {
        without(slide, &self.roles_left_out(slide.objects.iter().filter_map(|object| object.role.as_ref())))
    }

    /// A slide as it is drawn with this template as a version's ([`Theme::slide_in_version`]):
    /// naming this template, and without the words it has no box of exactly their role for. No
    /// other box takes them, unlike in the usual look ([`ThemeTemplate::shown`]).
    pub fn in_version(&self, slide: &Slide) -> Slide {
        let mut shown = slide.clone();
        shown.template = Some(self.id);
        shown.objects.retain(|object| {
            (self.free_form && object.frame.is_some())
                || object.role.as_ref().is_none_or(|role| self.style_for(role).is_some())
        });
        shown
    }

    /// A role no box of this template has yet, made from a name: "Verse Text" gives
    /// `verse-text`, or `verse-text-2` if that is taken.
    pub fn unused_role(&self, name: &str, also_taken: &[Role]) -> Role {
        let base = role_from_name(name);
        let taken = |role: &Role| self.style_for(role).is_some() || also_taken.contains(role);
        if !taken(&base) {
            return base;
        }
        (2..).map(|n| Role(format!("{}-{n}", base.0))).find(|role| !taken(role)).unwrap_or(base)
    }

    /// Its objects drawn behind the slide's words (`in_front` false), or
    /// those drawn in front of them, in order from the back.
    pub fn objects_on(&self, in_front: bool) -> impl Iterator<Item = &Object> {
        self.objects.iter().filter(move |object| self.in_front.contains(&object.id) == in_front)
    }

    /// The template as a slide the editor can work on: its shapes, pictures, videos, linked text and fixed
    /// text behind the words, then a text box for each of its boxes, saying `sample` (the app's
    /// sample words, "Text" in English: a template's boxes keep no words of their own, so they
    /// are never saved), carrying the box's whole look, place and name, then those in front of
    /// the words.
    pub fn as_slide(&self, sample: &str) -> Slide {
        // In the order they are drawn, from the back.
        let objects = self
            .objects_on(false)
            .cloned()
            .chain(self.boxes.iter().map(|style| {
                let mut object = Object::text(style.role.clone(), sample);
                object.name = style.label();
                object.frame = Some(style.rect);
                object.fill = style.background;
                object.gradient = style.background_gradient;
                if let ObjectKind::Text { style: own, .. } = &mut object.kind {
                    *own = TextStyle::all(style);
                }
                object
            }))
            .chain(self.objects_on(true).cloned())
            .collect();
        let mut slide = Slide::new(objects);
        slide.template = Some(self.id);
        slide
    }

    /// The template with its boxes and objects replaced by what the editor made of that slide.
    /// Each text box with a role becomes a box of the template, keeping its role, its place, its
    /// look and its name; two boxes cannot share a role (the first on the slide keeps it). A
    /// text box with no role is fixed text: it is kept with its words, carrying its whole look
    /// (so it never changes with the Main box's), and never given a role from its name. Shapes,
    /// pictures, videos, linked text and fixed text are kept in order: behind the words, or in front of them
    /// if a box for words is behind them on the slide.
    pub fn with_slide(&self, slide: &Slide) -> ThemeTemplate {
        let mut boxes: Vec<BoxStyle> = Vec::new();
        let (mut objects, mut front): (Vec<Object>, Vec<Object>) = (Vec::new(), Vec::new());
        for object in &slide.objects {
            if object.is_linked_text() {
                let mut linked = object.clone();
                let style = linked.text_style_mut().expect("linked text style");
                let base = self.object_text_base(object).expect("linked text base");
                *style = TextStyle::all(&style.over(&base));
                linked.frame = Some(object.frame.unwrap_or_else(|| self.place_for(object.role.as_ref())));
                if boxes.is_empty() { &mut objects } else { &mut front }.push(linked);
                continue;
            }
            let (ObjectKind::Text { style, .. }, Some(role)) = (&object.kind, object.role.clone()) else {
                let mut kept = object.clone();
                if let ObjectKind::Text { style, .. } = &mut kept.kind
                    && let Some(look) = self.text_style(None, style)
                {
                    *style = TextStyle::all(&look);
                    kept.frame.get_or_insert(self.place_for(None));
                }
                if boxes.is_empty() { &mut objects } else { &mut front }.push(kept);
                continue;
            };
            if boxes.iter().any(|have| have.role == role) {
                continue;
            }
            // A new box starts from the look of the box its role would otherwise fall back to.
            let base = self.box_for(Some(&role)).or(boxes.first()).unwrap_or(&FREE_FORM_TEXT);
            let mut look = style.over(base);
            look.rect = object.frame.unwrap_or(base.rect);
            // A name is kept only when it says more than the role does.
            let name = object.name.trim();
            look.name = (!name.is_empty() && name != role.label()).then(|| name.to_owned());
            look.role = role;
            look.background = object.fill;
            look.background_gradient = object.gradient;
            boxes.push(look);
        }
        let in_front = front.iter().map(|object| object.id).collect();
        objects.extend(front);
        ThemeTemplate {
            id: self.id,
            name: self.name.clone(),
            boxes,
            objects,
            in_front,
            songs: self.songs,
            bible: self.bible,
            free_form: self.free_form,
        }
    }
}

const MAIN_BOX: SlideRect = SlideRect { x: 120.0, y: 170.0, w: 1680.0, h: 400.0 };
static FREE_FORM_TEXT: LazyLock<BoxStyle> =
    LazyLock::new(|| builtin_box(Role::primary(), MAIN_BOX, 96.0, 40.0, Rgba::WHITE, 2.0));

fn builtin_box(role: Role, rect: SlideRect, size: f32, min_size: f32, fill: Rgba, outline: f32) -> BoxStyle {
    BoxStyle {
        role,
        name: None,
        rect,
        font_family: DEFAULT_FONT_FAMILY.to_owned(),
        weight: 700,
        italic: false,
        size,
        min_size,
        fill,
        background: None,
        background_gradient: None,
        align: Align::Center,
        outline_width: outline,
        outline_color: Rgba::BLACK,
        shadow: true,
        shadow_look: BUILTIN_SHADOW,
        valign: VAlign::Middle,
        caps: Caps::None,
        underline: false,
        strike: false,
        scaling: Scaling::TextDown,
        line_transform: LineTransform::None,
        line_height: LINE_HEIGHT,
        letter_spacing: 0.0,
        margins: [0.0; 4],
        line_fill: LineFill::default(),
        list: Default::default(),
        scroll: Default::default(),
        paragraph_spacing: 0.0,
        baseline: 0.0,
        gradient: Gradient::default(),
    }
}

impl Theme {
    /// The theme the app starts with: a large white main language above a smaller warm grey
    /// translation, both outlined and shadowed, with a small line for a Bible reference; and
    /// a second template for slides with one language, where the main language is centred.
    /// The theme Bible slides start with: the verse in one language above the same verse in
    /// another, each with its reference, in SoftPresenter Sans on black. It is kept as a theme file
    /// beside the code, `themes/bible.sptheme`, so it can be changed in the app and saved back.
    pub fn builtin_bible() -> Theme {
        // The file is part of the program and is checked by a test, so it always reads.
        Theme::from_json(include_str!("../themes/bible.sptheme")).unwrap_or_else(|_| Theme::builtin())
    }

    pub fn builtin() -> Theme {
        let main = LazyLock::force(&FREE_FORM_TEXT).clone();
        let translation = builtin_box(
            Role::translation(),
            SlideRect { x: 120.0, y: 610.0, w: 1680.0, h: 320.0 },
            64.0,
            30.0,
            Rgba::rgb(210, 206, 198),
            2.0,
        );
        // Where a Bible verse is from, small along the bottom. Songs do not use it.
        let reference = BoxStyle {
            weight: 500,
            ..builtin_box(
                Role::reference(),
                SlideRect { x: 120.0, y: 950.0, w: 1680.0, h: 80.0 },
                44.0,
                24.0,
                Rgba::WHITE,
                2.0,
            )
        };
        let main_alone = BoxStyle { rect: MIDDLE, ..main.clone() };
        // Bible slides: the layout of the built-in Bible theme (two translations, each with its
        // reference), which only Bible slides use.
        let [(two_id, two), (one_id, one), (_, bible_name), _] = BUILTIN_TEMPLATES;
        let bible = Theme::builtin_bible().templates.into_iter().next().map(|template| ThemeTemplate {
            id: BUILTIN_BIBLE_TEMPLATE,
            name: bible_name.to_owned(),
            songs: false,
            bible: true,
            ..template
        });
        let (id, name) = BUILTIN_THEME;
        Theme {
            id,
            name: name.to_owned(),
            templates: [
                ThemeTemplate {
                    id: two_id,
                    name: two.to_owned(),
                    boxes: vec![main, translation, reference.clone()],
                    objects: Vec::new(),
                    in_front: Vec::new(),
                    songs: true,
                    bible: false,
                    free_form: false,
                },
                ThemeTemplate {
                    id: one_id,
                    name: one.to_owned(),
                    boxes: vec![main_alone, reference],
                    objects: Vec::new(),
                    in_front: Vec::new(),
                    songs: true,
                    bible: false,
                    free_form: false,
                },
            ]
            .into_iter()
            .chain(bible)
            .chain([LazyLock::force(&BLANK_TEMPLATE).clone()])
            .collect(),
            background: None,
            background_picture: None,
            background_picture_name: None,
            versions: Vec::new(),
            end_look: EndLook::default(),
        }
    }

    /// The theme for a screen a streaming program lays over its camera: the words low on the
    /// picture, each line on a dark band of its own, so nothing is left there while no words are
    /// up. A song in both its languages where it has both; a verse in the first translation
    /// alone, with its reference. Its boxes end above the copyright line.
    pub fn builtin_stream() -> Theme {
        let low = |role: Role, y: f32, h: f32, size: f32, min_size: f32, valign: VAlign| BoxStyle {
            shadow: false,
            valign,
            line_fill: LineFill { on: true, color: Rgba { a: 184, ..Rgba::BLACK }, full_width: false },
            ..builtin_box(role, SlideRect { x: 120.0, y, w: 1680.0, h }, size, min_size, Rgba::WHITE, 0.0)
        };
        let main = |y, h, size, min_size| low(Role::primary(), y, h, size, min_size, VAlign::Bottom);
        let translation = BoxStyle {
            fill: Rgba::rgb(226, 222, 214),
            weight: 500,
            ..low(Role::translation(), 864.0, 140.0, 40.0, 24.0, VAlign::Top)
        };
        let reference = BoxStyle { weight: 500, ..low(Role::reference(), 948.0, 56.0, 32.0, 22.0, VAlign::Middle) };
        let [two, one, verse] = STREAM_TEMPLATES;
        let template = |(id, name): (Uuid, &str), boxes: Vec<BoxStyle>, bible: bool| ThemeTemplate {
            id,
            name: name.to_owned(),
            boxes,
            objects: Vec::new(),
            in_front: Vec::new(),
            songs: !bible,
            bible,
            free_form: false,
        };
        let (id, name) = STREAM_THEME;
        Theme {
            id,
            name: name.to_owned(),
            templates: vec![
                template(two, vec![main(680.0, 172.0, 50.0, 28.0), translation], false),
                template(one, vec![main(744.0, 260.0, 60.0, 32.0)], false),
                template(verse, vec![main(640.0, 296.0, 46.0, 26.0), reference], true),
            ],
            background: None,
            background_picture: None,
            background_picture_name: None,
            versions: Vec::new(),
            end_look: EndLook::default(),
        }
    }

    /// Templates a slide can name, with Blank first in the picker.
    pub fn slide_templates(&self) -> impl Iterator<Item = &ThemeTemplate> {
        std::iter::once(self.blank()).chain(self.templates.iter().filter(|template| template.id != BLANK_TEMPLATE_ID))
    }

    /// The theme's Blank template: its own, or the one every theme has.
    fn blank(&self) -> &ThemeTemplate {
        self.templates
            .iter()
            .find(|template| template.id == BLANK_TEMPLATE_ID)
            .unwrap_or_else(|| LazyLock::force(&BLANK_TEMPLATE))
    }

    /// The template a slide is drawn with. A slide that names a template gets it. Otherwise
    /// the template that suits it best: the first that has a box for every role on the slide
    /// and no language box the slide leaves empty. So with the built-in theme a slide with a
    /// translation uses "Two languages" and one without uses "One language".
    ///
    /// A slide that is only a picture or video of the media bin ([`Slide::media_alone`]) and
    /// names no template gets Blank: it is that media by itself, as the bin shows it. The
    /// templates for words would lay their shapes over it (a shade behind the words dimmed a
    /// video dragged into a song), with no words there to read.
    pub fn template_for(&self, slide: &Slide) -> Option<&ThemeTemplate> {
        if slide.template.is_none() && slide.media_alone() {
            return Some(self.blank());
        }
        self.template_for_words(slide)
    }

    /// The template a slide is drawn with as a slide of words, whatever it shows: the one it
    /// names, else the one that suits what is on it, as [`Theme::template_for`] chooses for
    /// every slide but one that is only media. For where such a slide is drawn without its
    /// media, and so as the empty slide it then is (the Announcements layer).
    pub fn template_for_words(&self, slide: &Slide) -> Option<&ThemeTemplate> {
        if let Some(id) = slide.template {
            // A slide shown in a version names that version's template (see `slide_in_version`).
            if let Some(named) = self.all_templates().find(|t| t.id == id) {
                return Some(named);
            }
            if id == BLANK_TEMPLATE_ID {
                return Some(&BLANK_TEMPLATE);
            }
        }
        // A Bible slide gets the theme's Bible template; a theme without one picks for it as
        // for a song, among all its templates.
        let bible = slide.template == Some(BIBLE_TEMPLATE);
        if bible && let Some(template) = self.bible_template() {
            return Some(template);
        }
        // A song picks among the templates for songs (all of them, if none is).
        let any_for_songs = self.templates.iter().any(|template| template.songs);
        best_fit(self.templates.iter().filter(|template| bible || template.songs || !any_for_songs), slide)
    }

    /// The template a slide is drawn with while a version is on, if the theme has one of that
    /// version for its kind: the version's Bible template for a Bible slide, and for a song's,
    /// among the version's templates for songs, the one that suits it. A version's template
    /// wins over one the slide names. `None` when the slide keeps the usual look, as a slide
    /// that is only media and names no template does (see [`Theme::template_for`]).
    pub fn version_template_for(&self, slide: &Slide, version: Uuid) -> Option<&ThemeTemplate> {
        let templates = &self.versions.iter().find(|have| have.id == version)?.templates;
        if slide.template.is_none() && slide.media_alone() {
            return None;
        }
        if slide.template == Some(BIBLE_TEMPLATE) {
            return templates.iter().find(|template| template.bible);
        }
        best_fit(templates.iter().filter(|template| template.songs), slide)
    }

    /// A slide as it is drawn while a version is on: drawn with the version's template, and
    /// without the words that template has no box for (the translation, say). `None` when the
    /// theme has nothing of that version for the slide's kind, which keeps the usual look.
    pub fn slide_in_version(&self, slide: &Slide, version: Uuid) -> Option<Slide> {
        Some(self.version_template_for(slide, version)?.in_version(slide))
    }

    /// Every template of the theme, the usual ones and each version's, for what must see all of
    /// them (the pictures they show, the fonts they use).
    pub fn all_templates(&self) -> impl Iterator<Item = &ThemeTemplate> {
        self.templates.iter().chain(self.versions.iter().flat_map(|version| &version.templates))
    }

    /// Every template of the theme, to change: the usual ones and each version's.
    pub fn all_templates_mut(&mut self) -> impl Iterator<Item = &mut ThemeTemplate> {
        self.templates.iter_mut().chain(self.versions.iter_mut().flat_map(|version| &mut version.templates))
    }

    /// Whether the theme has a version: templates kept for it.
    pub fn has_version(&self, version: Uuid) -> bool {
        self.versions.iter().any(|have| have.id == version && !have.templates.is_empty())
    }

    /// The usual templates (`None`) or a version's: empty for a version the theme hasn't.
    pub fn set(&self, version: Option<Uuid>) -> &[ThemeTemplate] {
        match version {
            None => &self.templates,
            Some(id) => self.versions.iter().find(|have| have.id == id).map_or(&[], |have| &have.templates),
        }
    }

    /// The usual templates, or a version's, to change; `None` for a version the theme hasn't.
    pub fn set_mut(&mut self, version: Option<Uuid>) -> Option<&mut Vec<ThemeTemplate>> {
        match version {
            None => Some(&mut self.templates),
            Some(id) => self.versions.iter_mut().find(|have| have.id == id).map(|have| &mut have.templates),
        }
    }

    /// Gives the theme a version, its templates copies of the usual templates at `from` (in that
    /// order), with ids of their own. Returns false, changing nothing, when the theme has the
    /// version already or nothing is to be copied.
    pub fn add_version(&mut self, version: &Version, from: &[usize]) -> bool {
        let copies: Vec<ThemeTemplate> = from
            .iter()
            .filter_map(|at| self.templates.get(*at))
            .map(|template| ThemeTemplate { id: Uuid::new_v4(), ..template.clone() })
            .collect();
        if copies.is_empty() || self.has_version(version.id) {
            return false;
        }
        self.versions.retain(|have| have.id != version.id);
        self.versions.push(ThemeVersion { id: version.id, name: version.name.clone(), templates: copies });
        true
    }

    /// Adds a copy of a usual template to a version the theme has. Returns its place in the
    /// version's templates.
    pub fn add_copy_to_version(&mut self, version: Uuid, from: usize) -> Option<usize> {
        let copy = ThemeTemplate { id: Uuid::new_v4(), ..self.templates.get(from)?.clone() };
        let templates = self.set_mut(Some(version))?;
        // One template of a set is the one Bible slides use.
        if copy.bible {
            templates.iter_mut().for_each(|template| template.bible = false);
        }
        templates.push(copy);
        Some(templates.len() - 1)
    }

    /// Takes a version out of the theme, with its templates. Returns true if it had it.
    pub fn remove_version(&mut self, version: Uuid) -> bool {
        let before = self.versions.len();
        self.versions.retain(|have| have.id != version);
        self.versions.len() != before
    }

    /// Renames a version the theme has. Returns true if it had it under another name.
    pub fn rename_version(&mut self, version: Uuid, name: &str) -> bool {
        match self.versions.iter_mut().find(|have| have.id == version && have.name != name) {
            Some(have) => {
                have.name = name.to_owned();
                true
            }
            None => false,
        }
    }

    /// The template Bible slides are drawn with, if the theme has one.
    pub fn bible_template(&self) -> Option<&ThemeTemplate> {
        self.templates.iter().find(|template| template.bible)
    }

    /// Where the template Bible slides are drawn with is in the list: the one for Bible slides,
    /// or with none, the one a Bible slide of two translations would get.
    pub fn bible_template_index(&self) -> usize {
        if let Some(at) = self.templates.iter().position(|template| template.bible) {
            return at;
        }
        let probe = Slide {
            template: Some(BIBLE_TEMPLATE),
            ..Slide::new(
                [Role::primary(), Role::reference(), Role::translation(), Role::translation_reference()]
                    .into_iter()
                    .map(|role| Object::text(role, String::new()))
                    .collect(),
            )
        };
        self.template_for(&probe).and_then(|found| self.templates.iter().position(|t| t.id == found.id)).unwrap_or(0)
    }

    /// Makes the template at `index` the one Bible slides are drawn with, and no other.
    pub fn set_bible_template(&mut self, index: usize) {
        self.set_bible_template_in(None, index);
    }

    /// Makes a template of the usual ones, or of a version, the one Bible slides are drawn with
    /// in that set, and no other of it.
    pub fn set_bible_template_in(&mut self, set: Option<Uuid>, index: usize) {
        for (at, template) in self.set_mut(set).into_iter().flatten().enumerate() {
            template.bible = at == index;
        }
    }

    /// The look a text object on a slide is drawn with.
    pub fn text_style_on(&self, slide: &Slide, role: Option<&Role>, own: &TextStyle) -> Option<BoxStyle> {
        self.template_for(slide)?.text_style(role, own)
    }

    /// The template a slide is drawn with ([`Theme::template_for`]) and the roles of its words
    /// that template leaves off the screen ([`ThemeTemplate::roles_left_out`]). The one decision
    /// a screen draws by ([`Theme::shown`]) and the Theme Editor says what is not shown by, so
    /// the two never disagree: words that go in a box that took the Main box's place are shown,
    /// and not said to be left out.
    pub fn left_out_of(&self, slide: &Slide) -> Option<(&ThemeTemplate, Vec<Role>)> {
        let template = self.template_for(slide)?;
        Some((template, template.roles_left_out(slide.objects.iter().filter_map(|object| object.role.as_ref()))))
    }

    /// A slide as a screen drawn with this theme shows it: without the words its template for
    /// the slide has no box for ([`Theme::left_out_of`], [`ThemeTemplate::shown`]).
    pub fn shown<'a>(&self, slide: &'a Slide) -> Cow<'a, Slide> {
        self.left_out_of(slide).map_or(Cow::Borrowed(slide), |(_, left_out)| without(slide, &left_out))
    }

    /// Where an object on a slide sits when it has no place of its own.
    pub fn place_on(&self, slide: &Slide, role: Option<&Role>) -> SlideRect {
        self.template_for(slide).map_or(MIDDLE, |template| template.place_for(role))
    }

    /// The box with a role in the theme's first template.
    pub fn style_for(&self, role: &Role) -> Option<&BoxStyle> {
        self.templates.first()?.style_for(role)
    }

    /// The look of a text object under the theme's first template.
    pub fn text_style(&self, role: Option<&Role>, own: &TextStyle) -> Option<BoxStyle> {
        self.templates.first()?.text_style(role, own)
    }

    /// Adds a template: a copy of the one at `index`, placed after it. Returns its place.
    pub fn add_template(&mut self, index: usize) -> usize {
        self.add_template_in(None, index).unwrap_or(0)
    }

    /// Adds a template to the usual ones or to a version's: a copy of the one at `index` of that
    /// set, placed after it. Returns its place in the set; `None` for a version the theme hasn't.
    pub fn add_template_in(&mut self, set: Option<Uuid>, index: usize) -> Option<usize> {
        let templates = self.set_mut(set)?;
        let taken = |name: &str| templates.iter().any(|t| t.name == name);
        let name = (templates.len() + 1..).map(|n| format!("Template {n}")).find(|name| !taken(name));
        let boxes = templates.get(index).map(|t| t.boxes.clone()).unwrap_or_default();
        let objects = templates.get(index).map(|t| t.objects.clone()).unwrap_or_default();
        let in_front = templates.get(index).map(|t| t.in_front.clone()).unwrap_or_default();
        // The copy is for songs if its original is; it is never also the Bible template.
        let songs = templates.get(index).is_none_or(|t| t.songs);
        let free_form = templates.get(index).is_some_and(|t| t.free_form);
        let at = (index + 1).min(templates.len());
        let name = name.unwrap_or_default();
        templates.insert(
            at,
            ThemeTemplate { id: Uuid::new_v4(), name, boxes, objects, in_front, songs, bible: false, free_form },
        );
        Some(at)
    }

    /// Removes a template. The last one cannot be removed. Returns true if it was removed.
    pub fn remove_template(&mut self, index: usize) -> bool {
        self.remove_template_in(None, index)
    }

    /// Removes a template of the usual ones or of a version's. The last usual template cannot
    /// be removed; a version's last takes the version out of the theme. Returns true if it was
    /// removed.
    pub fn remove_template_in(&mut self, set: Option<Uuid>, index: usize) -> bool {
        let least = if set.is_none() { 2 } else { 1 };
        let Some(templates) = self.set_mut(set).filter(|templates| templates.len() >= least && index < templates.len())
        else {
            return false;
        };
        templates.remove(index);
        self.versions.retain(|version| !version.templates.is_empty());
        true
    }

    /// Moves a template of a set one place earlier or later in it. Returns its new place.
    pub fn move_template_in(&mut self, set: Option<Uuid>, index: usize, earlier: bool) -> Option<usize> {
        let templates = self.set_mut(set)?;
        let to = if earlier { index.checked_sub(1)? } else { index + 1 };
        if to >= templates.len() || index >= templates.len() {
            return None;
        }
        templates.swap(index, to);
        Some(to)
    }

    /// The theme as a file's text.
    pub fn to_json(&self) -> String {
        let file = ThemeFileOut { format: THEME_FORMAT, version: THEME_VERSION, theme: self };
        // A theme has no value that JSON cannot hold, so this cannot fail.
        let mut text = serde_json::to_string_pretty(&file).unwrap_or_default();
        text.push('\n');
        text
    }

    /// Reads a theme file. The error is a plain sentence for the operator.
    pub fn from_json(text: &str) -> Result<Theme, String> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|e| format!("this is not a SoftPresenter theme file ({e})"))?;
        if !matches!(value.get("format").and_then(|f| f.as_str()), Some(THEME_FORMAT | OLD_THEME_FORMAT)) {
            return Err("this is not a SoftPresenter theme file".to_owned());
        }
        let version = value.get("version").and_then(serde_json::Value::as_u64).unwrap_or(0);
        if version == 0 || version > u64::from(THEME_VERSION) {
            return Err(format!(
                "the theme file was made by a newer SoftPresenter (format {version}; this one reads up to {THEME_VERSION})"
            ));
        }
        let file: ThemeFileIn =
            serde_json::from_value(value).map_err(|e| format!("the theme file is damaged ({e})"))?;
        if file.theme.templates.is_empty() {
            return Err("the theme file has no templates".to_owned());
        }
        Ok(file.theme)
    }
}

/// What a text object sets for itself. Every value that is `None` comes from the theme, so a
/// change to the theme still reaches every object that has not been restyled by hand.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TextStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    /// Font size in slide units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Rgba>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<Align>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline_width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline_color: Option<Rgba>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_look: Option<Shadow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valign: Option<VAlign>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caps: Option<Caps>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strike: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scaling: Option<Scaling>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_transform: Option<LineTransform>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter_spacing: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margins: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_fill: Option<LineFill>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<ListStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scroll: Option<Scroll>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paragraph_spacing: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<Gradient>,
}

impl TextStyle {
    /// True when nothing is set, so the object looks exactly as the theme has it.
    pub fn is_default(&self) -> bool {
        *self == TextStyle::default()
    }

    /// Every setting of a box's look, so a text object carries the look whole.
    pub fn all(look: &BoxStyle) -> TextStyle {
        TextStyle {
            font_family: Some(look.font_family.clone()),
            size: Some(look.size),
            weight: Some(look.weight),
            italic: Some(look.italic),
            fill: Some(look.fill),
            align: Some(look.align),
            outline_width: Some(look.outline_width),
            outline_color: Some(look.outline_color),
            shadow: Some(look.shadow),
            shadow_look: Some(look.shadow_look),
            valign: Some(look.valign),
            caps: Some(look.caps),
            underline: Some(look.underline),
            strike: Some(look.strike),
            scaling: Some(look.scaling),
            line_transform: Some(look.line_transform),
            line_height: Some(look.line_height),
            letter_spacing: Some(look.letter_spacing),
            margins: Some(look.margins),
            line_fill: Some(look.line_fill),
            list: Some(look.list),
            scroll: Some(look.scroll),
            paragraph_spacing: Some(look.paragraph_spacing),
            baseline: Some(look.baseline),
            gradient: Some(look.gradient),
        }
    }

    /// A theme style with this object's own settings put over it.
    pub fn over(&self, base: &BoxStyle) -> BoxStyle {
        let size = self.size.unwrap_or(base.size);
        BoxStyle {
            role: base.role.clone(),
            name: base.name.clone(),
            rect: base.rect,
            font_family: self.font_family.clone().unwrap_or_else(|| base.font_family.clone()),
            weight: self.weight.unwrap_or(base.weight),
            italic: self.italic.unwrap_or(base.italic),
            size,
            // A size chosen by hand can be smaller than the theme's floor.
            min_size: base.min_size.min(size),
            fill: self.fill.unwrap_or(base.fill),
            background: base.background,
            background_gradient: base.background_gradient,
            align: self.align.unwrap_or(base.align),
            outline_width: self.outline_width.unwrap_or(base.outline_width),
            outline_color: self.outline_color.unwrap_or(base.outline_color),
            shadow: self.shadow.unwrap_or(base.shadow),
            shadow_look: self.shadow_look.unwrap_or(base.shadow_look),
            valign: self.valign.unwrap_or(base.valign),
            caps: self.caps.unwrap_or(base.caps),
            underline: self.underline.unwrap_or(base.underline),
            strike: self.strike.unwrap_or(base.strike),
            scaling: self.scaling.unwrap_or(base.scaling),
            line_transform: self.line_transform.unwrap_or(base.line_transform),
            line_height: self.line_height.unwrap_or(base.line_height),
            letter_spacing: self.letter_spacing.unwrap_or(base.letter_spacing),
            margins: self.margins.unwrap_or(base.margins),
            line_fill: self.line_fill.unwrap_or(base.line_fill),
            list: self.list.unwrap_or(base.list),
            scroll: self.scroll.unwrap_or(base.scroll),
            paragraph_spacing: self.paragraph_spacing.unwrap_or(base.paragraph_spacing),
            baseline: self.baseline.unwrap_or(base.baseline),
            gradient: self.gradient.unwrap_or(base.gradient),
        }
    }

    /// The settings that make `wanted` out of `base`: only what differs is kept.
    pub fn between(base: &BoxStyle, wanted: &BoxStyle) -> TextStyle {
        TextStyle {
            font_family: (wanted.font_family != base.font_family).then(|| wanted.font_family.clone()),
            size: (wanted.size != base.size).then_some(wanted.size),
            weight: (wanted.weight != base.weight).then_some(wanted.weight),
            italic: (wanted.italic != base.italic).then_some(wanted.italic),
            fill: (wanted.fill != base.fill).then_some(wanted.fill),
            align: (wanted.align != base.align).then_some(wanted.align),
            outline_width: (wanted.outline_width != base.outline_width).then_some(wanted.outline_width),
            outline_color: (wanted.outline_color != base.outline_color).then_some(wanted.outline_color),
            shadow: (wanted.shadow != base.shadow).then_some(wanted.shadow),
            shadow_look: (wanted.shadow_look != base.shadow_look).then_some(wanted.shadow_look),
            valign: (wanted.valign != base.valign).then_some(wanted.valign),
            caps: (wanted.caps != base.caps).then_some(wanted.caps),
            underline: (wanted.underline != base.underline).then_some(wanted.underline),
            strike: (wanted.strike != base.strike).then_some(wanted.strike),
            scaling: (wanted.scaling != base.scaling).then_some(wanted.scaling),
            line_transform: (wanted.line_transform != base.line_transform).then_some(wanted.line_transform),
            line_height: (wanted.line_height != base.line_height).then_some(wanted.line_height),
            letter_spacing: (wanted.letter_spacing != base.letter_spacing).then_some(wanted.letter_spacing),
            margins: (wanted.margins != base.margins).then_some(wanted.margins),
            line_fill: (wanted.line_fill != base.line_fill).then_some(wanted.line_fill),
            list: (wanted.list != base.list).then_some(wanted.list),
            scroll: (wanted.scroll != base.scroll).then_some(wanted.scroll),
            paragraph_spacing: (wanted.paragraph_spacing != base.paragraph_spacing).then_some(wanted.paragraph_spacing),
            baseline: (wanted.baseline != base.baseline).then_some(wanted.baseline),
            gradient: (wanted.gradient != base.gradient).then_some(wanted.gradient),
        }
    }
}

/// The font families a presentation is drawn with under a theme, each once, in name order.
pub fn fonts_used(presentation: &crate::Presentation, theme: &Theme) -> Vec<String> {
    let mut families: Vec<String> = Vec::new();
    for (_, slide) in presentation.slides() {
        // As the usual look draws it, and as each of the theme's versions does.
        let in_versions = theme.versions.iter().filter_map(|version| theme.slide_in_version(slide, version.id));
        for shown in std::iter::once(std::borrow::Cow::Borrowed(slide)).chain(in_versions.map(std::borrow::Cow::Owned))
        {
            for object in &shown.objects {
                let crate::ObjectKind::Text { style, .. } = &object.kind else { continue };
                if let Some(drawn) = theme.text_style_on(&shown, object.role.as_ref(), style)
                    && !families.contains(&drawn.font_family)
                {
                    families.push(drawn.font_family);
                }
                // Words given a font of their own.
                for family in object.spans().iter().filter_map(|span| span.style.font_family.as_ref()) {
                    if !families.contains(family) {
                        families.push(family.clone());
                    }
                }
            }
            // And the fixed text of the template that draws it.
            let Some(template) = theme.template_for(&shown) else { continue };
            for object in template.objects.iter().filter(|object| !object.hidden) {
                let crate::ObjectKind::Text { style, .. } = &object.kind else { continue };
                if let Some(drawn) = template.text_style(None, style)
                    && !families.contains(&drawn.font_family)
                {
                    families.push(drawn.font_family);
                }
            }
        }
    }
    families.sort_by_key(|name| name.to_lowercase());
    families
}

/// The fonts in `used` that are not among `installed`, comparing names without regard to case.
/// A song that names one of these is drawn with a substitute on this computer.
pub fn missing_fonts(used: &[String], installed: &[String]) -> Vec<String> {
    used.iter().filter(|name| !installed.iter().any(|have| have.eq_ignore_ascii_case(name))).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A slide that is only a video of the media bin (a video dragged into a song, Add to Song
    /// as Slide) is drawn with Blank, in a version too: a theme whose templates for songs lay a
    /// shade behind the words laid it over the video, which looked faint beside the same video
    /// shown from the bin. With words on it, or a template named by hand, it is laid out as
    /// any slide.
    #[test]
    fn a_slide_that_is_only_media_gets_blank_and_none_of_the_layouts_for_words() {
        let mut theme = Theme::builtin();
        let mut shade = Object::shape(crate::Shape::Rectangle);
        (shade.frame, shade.opacity, shade.fill) = (Some(crate::WHOLE_SLIDE), 0.55, Some(Rgba::BLACK));
        let for_songs: Vec<usize> = (0..theme.templates.len()).filter(|at| theme.templates[*at].songs).collect();
        assert!(!for_songs.is_empty());
        for at in &for_songs {
            theme.templates[*at].objects.push(shade.clone());
        }
        let version = Version { id: Uuid::new_v4(), name: "Stream".to_owned() };
        assert!(theme.add_version(&version, &for_songs));
        let shaded = |template: Option<&ThemeTemplate>| template.is_some_and(|template| !template.objects.is_empty());

        let video = Slide { actions: vec![crate::ShowAction::Media { id: Uuid::new_v4() }], ..Slide::new(Vec::new()) };
        assert!(video.media_alone());
        let drawn_with = theme.template_for(&video).expect("a template");
        assert_eq!(drawn_with.id, BLANK_TEMPLATE_ID, "drawn with {}", drawn_with.name);
        assert!(drawn_with.objects.is_empty() && drawn_with.free_form);
        assert!(theme.version_template_for(&video, version.id).is_none());
        assert!(theme.slide_in_version(&video, version.id).is_none(), "the version leaves it as it is");
        // Where it is drawn without its media, it is the empty slide of words it then is.
        assert!(shaded(theme.template_for_words(&video)));
        assert_eq!(
            theme.template_for_words(&video).map(|t| t.id),
            theme.template_for(&Slide::new(Vec::new())).map(|t| t.id)
        );

        // An empty slide that shows no media, and one with words over its media, keep the
        // layout for words, shade and all, as before.
        let empty = Slide::new(Vec::new());
        let mut words = video.clone();
        words.objects.push(Object::text(Role::primary(), "Words"));
        for slide in [&empty, &words] {
            assert!(!slide.media_alone());
            assert!(shaded(theme.template_for(slide)));
            assert!(shaded(theme.version_template_for(slide, version.id)));
        }
        // A template named by hand is kept, and a version's still takes its place.
        let named = Slide { template: Some(theme.templates[for_songs[0]].id), ..video.clone() };
        assert!(shaded(theme.template_for(&named)));
        assert!(shaded(theme.version_template_for(&named, version.id)));
    }

    #[test]
    fn the_end_marks_look_is_the_themes_and_as_it_comes_it_is_three_stars_at_80_percent() {
        // As it comes: the mark as it always was, and the theme's file says nothing of it.
        let theme = Theme::builtin();
        let usual = EndLook {
            mark: EndMark::Star,
            size: 80,
            colour: None,
            place: EndPlace::Under,
            under: EndUnder::EachLanguage,
        };
        assert_eq!((theme.end_look, EndLook::default()), (usual, usual));
        assert_eq!(usual.mark.text(), "*\u{a0}\u{a0}\u{a0}\u{a0}*\u{a0}\u{a0}\u{a0}\u{a0}*");
        let saved = theme.to_json();
        assert!(!saved.contains("end_look"), "an untouched theme's file is as it was");
        // A theme file written before themes had the look reads with the usual one.
        assert_eq!(Theme::from_json(&saved).expect("read").end_look, usual);
        // A look chosen goes into the file and comes back.
        let yellow = Rgba::rgb(0xff, 0xc4, 0x00);
        let chosen =
            EndLook { mark: EndMark::Bullet, size: 120, colour: Some(yellow), place: EndPlace::Bottom, ..usual };
        let dotted = Theme { end_look: chosen, ..theme.clone() };
        let saved = dotted.to_json();
        assert!(saved.contains("end_look") && saved.contains("\u{2022}"), "{saved}");
        let back = Theme::from_json(&saved).expect("read");
        assert_eq!(back.end_look, chosen);
        assert_eq!(back, dotted, "and the rest of the theme with it");
        // The seven, in their order, each three of its mark four spaces apart.
        let marks: String = EndMark::ALL.iter().map(|mark| mark.glyph()).collect();
        assert_eq!(marks, "*-\u{b0}\u{2022}\u{25cf}\u{25aa}\u{25a0}");
        for mark in EndMark::ALL {
            let text = mark.text();
            assert_eq!(text.chars().filter(|c| *c == mark.glyph()).count(), 3, "{text}");
            assert_eq!(text.chars().filter(|c| *c == '\u{a0}').count(), 8, "{text}");
            let named = Theme { end_look: EndLook { mark, ..usual }, ..theme.clone() };
            assert_eq!(Theme::from_json(&named.to_json()).expect("read").end_look.mark, mark);
        }
    }

    #[test]
    fn the_end_marks_size_steps_by_ten_and_stops_at_40_and_160() {
        let mut look = EndLook::default();
        let mut sizes = vec![look.size];
        for _ in 0..12 {
            look = look.stepped(true);
            sizes.push(look.size);
        }
        assert_eq!(sizes, [80, 90, 100, 110, 120, 130, 140, 150, 160, 160, 160, 160, 160]);
        for _ in 0..20 {
            look = look.stepped(false);
        }
        assert_eq!(look.size, 40, "never under 40");
        assert_eq!(look.stepped(false).size, 40);
        assert_eq!(look.stepped(true).size, 50);
        // Nothing else of the look changes with its size.
        let chosen = EndLook { mark: EndMark::Square, place: EndPlace::Bottom, ..EndLook::default() };
        assert_eq!(chosen.stepped(true), EndLook { size: 90, ..chosen });
    }

    #[test]
    fn a_look_this_copy_cant_read_keeps_the_theme_and_falls_back_field_by_field() {
        let theme = Theme::builtin();
        let with = |look: &str| -> Theme {
            let mut file: serde_json::Value = serde_json::from_str(&theme.to_json()).expect("a theme's file");
            file["theme"]["end_look"] = serde_json::from_str(look).expect("JSON");
            Theme::from_json(&file.to_string()).expect("the theme reads")
        };
        let usual = EndLook::default();
        // A newer copy's mark, a size that is no number, a colour and a place that aren't ones.
        let odd = with(r#"{"mark": "\u2605", "size": "big", "colour": "red", "place": "top"}"#);
        assert_eq!(odd.end_look, usual);
        assert_eq!(odd.templates, theme.templates, "the theme itself is whole");
        // What can be read is kept beside what can't.
        let part = with(r#"{"mark": "-", "size": 300, "colour": 7, "place": "bottom"}"#);
        assert_eq!(
            part.end_look,
            EndLook { mark: EndMark::Dash, size: 160, colour: None, place: EndPlace::Bottom, ..usual }
        );
        assert_eq!(with(r#"{"size": 12}"#).end_look.size, 40);
        assert_eq!(with(r#"{"size": 104.9}"#).end_look.size, 100, "to the nearest step");
        // Not an object at all.
        for look in ["null", "7", "\"stars\"", "[]"] {
            assert_eq!(with(look).end_look, usual, "{look}");
        }
        // An "under" this copy doesn't know is a mark under each language's words.
        for under in [r#""first""#, "7", "null", r#"{"last": true}"#] {
            let look = format!(r#"{{"mark": "-", "place": "under", "under": {under}}}"#);
            assert_eq!(with(&look).end_look, EndLook { mark: EndMark::Dash, ..usual }, "{under}");
        }
        assert_eq!(with(r#"{"under": "last"}"#).end_look.under, EndUnder::LastWords);
    }

    #[test]
    fn under_each_language_is_the_usual_and_only_the_last_words_is_saved() {
        let theme = Theme::builtin();
        let usual = EndLook::default();
        assert_eq!(usual.under, EndUnder::EachLanguage, "a theme that never chose has a mark under each language");
        // A look of its own with the usual "under": its file is as it was before there was a
        // choice, word for word.
        let yellow = Rgba::rgb(0xff, 0xc4, 0x00);
        let chosen =
            EndLook { mark: EndMark::Bullet, size: 120, colour: Some(yellow), place: EndPlace::Bottom, ..usual };
        let saved = Theme { end_look: chosen, ..theme.clone() }.to_json();
        assert!(!saved.contains("\"under\""), "{saved}");
        let file: serde_json::Value = serde_json::from_str(&saved).expect("a theme's file");
        let look = &file["theme"]["end_look"];
        let mut fields: Vec<&str> = look.as_object().expect("an object").keys().map(String::as_str).collect();
        fields.sort_unstable();
        assert_eq!(fields, ["colour", "mark", "place", "size"], "{look}");
        // The last words only goes into the file and comes back; the rest with it.
        let one = EndLook { under: EndUnder::LastWords, ..usual };
        assert!(!one.is_usual(), "a theme that chose one mark keeps its choice");
        let saved = Theme { end_look: one, ..theme.clone() }.to_json();
        let file: serde_json::Value = serde_json::from_str(&saved).expect("a theme's file");
        assert_eq!(file["theme"]["end_look"]["under"], "last", "{saved}");
        assert_eq!(Theme::from_json(&saved).expect("read").end_look, one);
        let both = EndLook { under: EndUnder::LastWords, ..chosen };
        assert_eq!(
            Theme::from_json(&Theme { end_look: both, ..theme.clone() }.to_json()).expect("read").end_look,
            both
        );
        // A file written before there was a choice reads as each language's.
        let mut old: serde_json::Value = serde_json::from_str(&theme.to_json()).expect("a theme's file");
        old["theme"]["end_look"] = serde_json::json!({"mark": "*", "size": 80, "place": "under"});
        assert_eq!(Theme::from_json(&old.to_string()).expect("read").end_look, usual);
        // Stepping the size keeps it.
        assert_eq!(one.stepped(true), EndLook { size: 90, ..one });
    }

    #[test]
    fn the_built_in_bible_theme_reads_and_has_both_languages_with_their_references() {
        let theme = Theme::builtin_bible();
        assert_eq!((theme.id, theme.name.as_str()), (BIBLE_THEME_ID, "Bible"));
        let roles: Vec<String> = theme.templates[0].boxes.iter().map(|b| b.role.0.clone()).collect();
        assert_eq!(roles, ["primary", "reference", "translation", "translation-reference"]);
        assert!(theme.background_picture.is_none(), "no picture is built in");
    }

    #[test]
    fn new_looks_use_the_default_typeface_and_a_saved_look_keeps_its_own() {
        assert_eq!(Theme::builtin().templates[0].boxes[0].font_family, DEFAULT_FONT_FAMILY);
        let mut theme = Theme::builtin();
        theme.templates[0].boxes[0].font_family = "Helvetica Neue".to_owned();
        let back = Theme::from_json(&theme.to_json()).unwrap();
        assert_eq!(back.templates[0].boxes[0].font_family, "Helvetica Neue");
        // A file must name its font: one that doesn't is not read as having the default.
        let unnamed = theme.to_json().replace("\"font_family\": \"Helvetica Neue\",", "");
        assert!(Theme::from_json(&unnamed).is_err());
    }

    #[test]
    fn a_theme_saved_before_the_project_was_renamed_still_opens() {
        let text = Theme::builtin().to_json().replace(THEME_FORMAT, OLD_THEME_FORMAT);
        assert!(text.contains("presentercraft-theme"));
        assert!(Theme::from_json(&text).is_ok());
    }

    #[test]
    fn a_themes_picture_and_new_text_settings_survive_its_file() {
        let mut theme = Theme::builtin();
        theme.background_picture = Some("abc.png".to_owned());
        theme.background_picture_name = Some("Sunday Morning.png".to_owned());
        let first = &mut theme.templates[0].boxes[0];
        first.line_fill = LineFill { on: true, full_width: true, ..LineFill::default() };
        first.list = ListStyle::Numbers;
        first.scroll = Scroll::Up;
        let back = Theme::from_json(&theme.to_json()).unwrap();
        assert_eq!(back, theme);
        // A theme file from before these settings reads with them off.
        let mut old = Theme::builtin();
        old.background_picture = None;
        let plain = Theme::from_json(&old.to_json()).unwrap();
        assert_eq!(plain.templates[0].boxes[0].scroll, Scroll::None);
    }

    #[test]
    fn lists_mark_each_line_with_words_and_skip_blank_ones() {
        assert_eq!(ListStyle::Numbers.apply("One\n\nTwo\n  Three"), "1.  One\n\n2.  Two\n3.  Three");
        assert_eq!(ListStyle::Bullets.apply("One"), "•  One");
        assert_eq!(ListStyle::None.apply("One\nTwo"), "One\nTwo");
    }

    fn slide_with(roles: &[Role]) -> Slide {
        Slide::new(roles.iter().map(|role| Object::text(role.clone(), "words")).collect())
    }

    #[test]
    fn a_theme_survives_its_file_and_other_files_are_refused() {
        let mut theme = Theme::builtin();
        theme.name = "Sunday".to_owned();
        theme.background = Some(Rgba::rgb(10, 20, 30));
        theme.add_template(0);
        assert_eq!(Theme::from_json(&theme.to_json()), Ok(theme));
        assert!(Theme::from_json("{}").unwrap_err().contains("not a SoftPresenter theme file"));
        assert!(Theme::from_json("rubbish").is_err());
        let newer = Theme::builtin().to_json().replace("\"version\": 2", "\"version\": 99");
        assert!(Theme::from_json(&newer).unwrap_err().contains("newer"));
    }

    #[test]
    fn a_file_from_before_free_templates_becomes_two_templates() {
        let builtin = Theme::builtin();
        let boxes = serde_json::to_value(&builtin.templates[0].boxes).unwrap();
        let old = serde_json::json!({
            "format": "softpresenter-theme",
            "version": 1,
            "theme": {
                "id": "cc15f92e-1009-4005-a005-c60a8a341f8a",
                "name": "Old",
                "boxes": boxes,
                "solo_primary": { "x": 1.0, "y": 2.0, "w": 3.0, "h": 4.0 },
                "template_names": ["Lyrics", null]
            }
        });
        let theme = Theme::from_json(&old.to_string()).unwrap();
        assert_eq!(theme.templates.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Lyrics", "One language"]);
        assert_eq!(theme.templates[0].boxes, builtin.templates[0].boxes);
        // Written out, it is a file of the new kind that reads back the same.
        assert_eq!(Theme::from_json(&theme.to_json()), Ok(theme.clone()));
        assert!(theme.to_json().contains("\"version\": 2"));
        // Read again, the templates have the same ids.
        let again = Theme::from_json(&old.to_string()).unwrap();
        assert_eq!(again.templates[1].id, theme.templates[1].id);
        assert_ne!(theme.templates[0].id, theme.templates[1].id);
        // The second has no translation, and the main box where it used to go alone.
        assert!(theme.templates[1].style_for(&Role::translation()).is_none());
        assert_eq!(theme.templates[1].style_for(&Role::primary()).unwrap().rect.x, 1.0);
    }

    /// The built-in theme with an "Offering" version: copies of its two song templates, the
    /// first without the translation box and with a picture where it was.
    fn with_offering() -> (Theme, Uuid) {
        let mut theme = Theme::builtin();
        let offering = Version { id: Uuid::from_u128(77), name: "Offering".to_owned() };
        assert!(theme.add_version(&offering, &[0, 1]));
        let first = &mut theme.versions[0].templates[0];
        first.boxes.retain(|look| look.role != Role::translation());
        first.objects.push(Object::image("give.png".to_owned(), "Give".to_owned(), 400, 400));
        (theme, offering.id)
    }

    #[test]
    fn a_version_draws_its_kind_with_its_own_templates_and_others_keep_the_usual_look() {
        let (theme, offering) = with_offering();
        let song = slide_with(&[Role::primary(), Role::translation()]);
        let shown = theme.slide_in_version(&song, offering).expect("the theme has the version for songs");
        let used = theme.template_for(&shown).unwrap();
        assert_eq!(used.id, theme.versions[0].templates[0].id, "drawn with the version's template");
        assert!(theme.templates.iter().all(|usual| usual.id != used.id));
        // Without the version on, the same slide is drawn as it always was.
        assert_eq!(theme.template_for(&song).unwrap().name, "Two languages");
        assert_eq!(theme.template_for(&song).unwrap().id, theme.templates[0].id);
        // A theme without the version keeps the usual look, and so does a kind the version has
        // no template for (this one has none for Bible slides).
        assert!(Theme::builtin().slide_in_version(&song, offering).is_none());
        let mut bible = slide_with(&[Role::primary(), Role::reference()]);
        bible.template = Some(BIBLE_TEMPLATE);
        assert!(theme.slide_in_version(&bible, offering).is_none());
        // Given a Bible template of its own, the version draws Bible slides with it.
        let mut with_bible = theme.clone();
        let bible_at = with_bible.bible_template_index();
        let at = with_bible.add_copy_to_version(offering, bible_at).unwrap();
        let shown = with_bible.slide_in_version(&bible, offering).unwrap();
        assert_eq!(with_bible.template_for(&shown).unwrap().id, with_bible.versions[0].templates[at].id);
        // A version's templates are never chosen for a slide when it is off.
        assert_eq!(with_bible.template_for(&bible).unwrap().id, with_bible.templates[bible_at].id);
    }

    #[test]
    fn words_with_no_box_in_the_versions_template_are_left_off() {
        let (theme, offering) = with_offering();
        let mut song = slide_with(&[Role::primary(), Role::translation()]);
        song.objects.push(Object::image("own.png".to_owned(), "Own".to_owned(), 400, 400));
        let shown = theme.slide_in_version(&song, offering).unwrap();
        let roles: Vec<Option<&Role>> = shown.objects.iter().map(|object| object.role.as_ref()).collect();
        assert_eq!(roles, [Some(&Role::primary()), None], "the translation goes; the slide's own picture stays");
        assert_eq!(shown.id, song.id);
    }

    /// A theme saved with a box named "Main" in place of a version's Main box, as a church's
    /// "Concert Translation" was: its "Two languages" had the boxes `translation` and `main`, its
    /// "One language" `reference` and `main` (a role of the box's own, made from its name).
    #[test]
    fn a_box_named_main_left_in_place_of_the_main_box_is_read_back_as_the_main_box() {
        let (mut theme, offering) = with_offering();
        let made_from_main = Role("main".to_owned());
        let named_main = |style: &BoxStyle| BoxStyle { role: made_from_main.clone(), ..style.clone() };
        let usual = Theme::builtin();
        let (two, one) = (&usual.templates[0], &usual.templates[1]);
        let main_of = |template: &ThemeTemplate| template.style_for(&Role::primary()).unwrap().clone();
        theme.versions[0].templates[0].boxes =
            vec![two.style_for(&Role::translation()).unwrap().clone(), named_main(&main_of(two))];
        theme.versions[0].templates[1].boxes =
            vec![one.style_for(&Role::reference()).unwrap().clone(), named_main(&main_of(one))];
        // A template with its Main box and a box named "Main" besides keeps both as they are.
        theme.templates[1].boxes.push(named_main(&main_of(one)));
        // A Bible template whose boxes all have roles of its own, one of them `main`, and none the
        // main words', and a copy of it in the version: the Bible page names the boxes its
        // translations go in by role, so a verse kept for `main` must still find it.
        let bible_at = theme.bible_template_index();
        let bible_roles = ["main", "ru-ref", "en-verse", "en-ref"];
        for (style, own) in theme.templates[bible_at].boxes.iter_mut().zip(bible_roles) {
            style.role = Role(own.to_owned());
        }
        assert!(theme.templates[bible_at].style_for(&Role::primary()).is_none());
        let bible_copy = theme.add_copy_to_version(offering, bible_at).unwrap();
        let mut verse = slide_with(&[made_from_main.clone(), Role("ru-ref".to_owned())]);
        verse.template = Some(BIBLE_TEMPLATE);
        let song = slide_with(&[Role::primary(), Role::translation()]);
        let alone = slide_with(&[Role::primary()]);
        // As it was: in the version, the main words were left off the screen.
        assert_eq!(roles_of(&theme.slide_in_version(&song, offering).unwrap()), ["translation"]);
        assert!(theme.slide_in_version(&alone, offering).unwrap().objects.is_empty());

        let read = Theme::from_json(&theme.to_json()).unwrap();
        let roles =
            |template: &ThemeTemplate| template.boxes.iter().map(|style| style.role.0.clone()).collect::<Vec<_>>();
        assert_eq!(roles(&read.versions[0].templates[0]), ["translation", "primary"]);
        assert_eq!(roles(&read.versions[0].templates[1]), ["reference", "primary"]);
        // Only the role changed: the box keeps its look, place and name.
        assert_eq!(read.versions[0].templates[0].boxes[1], BoxStyle { role: Role::primary(), ..main_of(two) });
        // Nothing else of the theme changed: not a template with a Main box, not a Bible
        // template's roles of its own, `main` too, nor the version's copy of it.
        assert_eq!(read.templates, theme.templates);
        assert_eq!(roles(&read.templates[1]), ["primary", "reference", "main"]);
        assert_eq!(roles(&read.templates[bible_at]), bible_roles);
        assert_eq!(read.versions[0].templates[bible_copy], theme.versions[0].templates[bible_copy]);
        assert_eq!(roles_of(&read.slide_in_version(&verse, offering).unwrap()), ["main", "ru-ref"]);
        // In the version, a song's slide keeps its main words and their translation, and one in
        // a language its words.
        assert_eq!(roles_of(&read.slide_in_version(&song, offering).unwrap()), ["primary", "translation"]);
        assert_eq!(roles_of(&read.slide_in_version(&alone, offering).unwrap()), ["primary"]);
        // Saved again, it reads the same.
        assert_eq!(Theme::from_json(&read.to_json()).unwrap(), read);
        // A box named "Translation" or "Reference" was given the app's own role all along; only
        // "Main" made one of its own.
        assert_eq!(role_from_name("Translation"), Role::translation());
        assert_eq!(role_from_name("Reference"), Role::reference());
        assert_eq!(role_from_name("Main"), made_from_main);
    }

    #[test]
    fn a_versions_template_wins_over_the_one_a_slide_names() {
        let (theme, offering) = with_offering();
        let mut named = slide_with(&[Role::primary()]);
        named.template = Some(theme.templates[1].id);
        let shown = theme.slide_in_version(&named, offering).unwrap();
        let used = theme.template_for(&shown).unwrap();
        // Of the version's templates, the first that suits the slide (both do: the first has
        // lost its translation box), not the usual one it names.
        assert_eq!(used.id, theme.versions[0].templates[0].id);
        assert_ne!(used.id, theme.templates[1].id);
    }

    #[test]
    fn a_versions_last_template_takes_it_out_of_the_theme_and_the_usual_last_stays() {
        let (mut theme, offering) = with_offering();
        assert!(theme.has_version(offering));
        assert_eq!(all_versions(std::slice::from_ref(&theme)).len(), 1);
        assert!(theme.remove_template_in(Some(offering), 0));
        assert!(theme.has_version(offering));
        assert!(theme.remove_template_in(Some(offering), 0));
        assert!(!theme.has_version(offering) && theme.versions.is_empty());
        assert!(all_versions(std::slice::from_ref(&theme)).is_empty());
        while theme.templates.len() > 1 {
            assert!(theme.remove_template_in(None, 0));
        }
        assert!(!theme.remove_template_in(None, 0), "a theme keeps one usual template");
        // A version is given once.
        let (mut again, offering) = with_offering();
        let version = Version { id: offering, name: "Offering".to_owned() };
        assert!(!again.add_version(&version, &[0]));
        assert!(again.rename_version(offering, "Giving") && again.versions[0].name == "Giving");
        assert!(again.remove_version(offering) && !again.has_version(offering));
    }

    #[test]
    fn versions_are_listed_once_across_themes_and_a_set_moves_and_marks_its_own_bible_template() {
        let (built_in, offering) = with_offering();
        let (mut lower, _) = with_offering();
        lower.id = Uuid::from_u128(5);
        let communion = Version { id: Uuid::from_u128(78), name: "Communion".to_owned() };
        assert!(lower.add_version(&communion, &[1]));
        let names: Vec<String> = all_versions(&[built_in, lower.clone()]).into_iter().map(|v| v.name).collect();
        assert_eq!(names, ["Offering", "Communion"]);
        let first = lower.versions[0].templates[0].id;
        assert_eq!(lower.move_template_in(Some(offering), 0, false), Some(1));
        assert_eq!(lower.versions[0].templates[1].id, first);
        assert_eq!(lower.move_template_in(Some(offering), 1, false), None);
        lower.set_bible_template_in(Some(offering), 0);
        assert!(lower.versions[0].templates[0].bible && !lower.versions[0].templates[1].bible);
        assert!(lower.bible_template().is_some_and(|usual| lower.templates.iter().any(|t| t.id == usual.id)));
        assert_eq!(lower.add_template_in(Some(offering), 0), Some(1));
        assert_eq!(lower.set(Some(offering)).len(), 3);
        assert!(lower.set(Some(Uuid::from_u128(99))).is_empty());
        // What must see every template (pictures, fonts) sees the versions' too.
        let all = lower.templates.len() + lower.versions.iter().map(|v| v.templates.len()).sum::<usize>();
        assert_eq!(lower.all_templates().count(), all);
        assert_eq!(lower.all_templates_mut().count(), all);
        let (mut fonts, _) = with_offering();
        for template in &mut fonts.versions[0].templates {
            template.boxes.iter_mut().for_each(|look| look.font_family = "Georgia".to_owned());
        }
        let used = fonts_used(&crate::parse_song_text("S", "A\n"), &fonts);
        assert!(used.iter().any(|font| font == "Georgia"), "the version's font is used too: {used:?}");
    }

    #[test]
    fn a_theme_with_versions_survives_its_file_and_one_without_is_written_as_before() {
        let (theme, _) = with_offering();
        let text = theme.to_json();
        assert!(text.contains("\"versions\""));
        assert_eq!(Theme::from_json(&text), Ok(theme));
        // Without versions, nothing new is written: the file reads and writes as it always did.
        let plain = Theme::builtin().to_json();
        assert!(!plain.contains("versions") && plain.contains("\"version\": 2"));
        assert_eq!(Theme::from_json(&plain).unwrap().to_json(), plain);
        let bible = include_str!("../themes/bible.sptheme");
        let read = Theme::from_json(bible).unwrap();
        assert!(read.versions.is_empty());
        assert_eq!(Theme::from_json(&read.to_json()), Ok(read));
    }

    #[test]
    fn a_slide_gets_the_template_that_suits_it_or_the_one_it_names() {
        let theme = Theme::builtin();
        let name = |slide: &Slide| theme.template_for(slide).unwrap().name.clone();
        assert_eq!(name(&slide_with(&[Role::primary(), Role::translation()])), "Two languages");
        assert_eq!(name(&slide_with(&[Role::primary()])), "One language");
        assert_eq!(name(&slide_with(&[Role::primary(), Role::reference()])), "One language");
        // A slide that names a template gets that one, whatever is on it.
        let mut named = slide_with(&[Role::primary()]);
        named.template = Some(theme.templates[0].id);
        assert_eq!(name(&named), "Two languages");
        // A name the theme does not have falls back to what suits the slide.
        named.template = Some(Uuid::from_u128(999));
        assert_eq!(name(&named), "One language");
        // The main box sits in a different place in each.
        let two = slide_with(&[Role::primary(), Role::translation()]);
        let one = slide_with(&[Role::primary()]);
        assert_ne!(theme.place_on(&two, Some(&Role::primary())), theme.place_on(&one, Some(&Role::primary())));
    }

    /// The theme for the stream: everything low on the picture and clear of the copyright line,
    /// nothing that would stay over the camera without words, a song in both its languages where
    /// it has both, and a verse in the first translation with its reference, whichever theme's
    /// template the slide names.
    #[test]
    fn the_streams_theme_is_low_with_songs_in_both_languages_and_verses_in_the_first() {
        let theme = Theme::builtin_stream();
        assert_eq!((theme.id, theme.name.as_str()), STREAM_THEME);
        assert_eq!(Theme::from_json(&theme.to_json()), Ok(theme.clone()), "it is kept as any theme is");
        assert!(theme.background.is_none() && theme.background_picture.is_none());
        for template in &theme.templates {
            assert!(template.objects.is_empty(), "{}: a shape would stay with no words up", template.name);
            for style in &template.boxes {
                assert!(style.rect.y >= 600.0 && style.rect.y + style.rect.h <= 1020.0, "{:?}", style.rect);
                assert!(style.line_fill.on && !style.line_fill.full_width && style.scaling == Scaling::TextDown);
            }
            for (at, one) in template.boxes.iter().enumerate() {
                for other in &template.boxes[at + 1..] {
                    assert!(one.rect.y + one.rect.h <= other.rect.y, "{}: one box over another", template.name);
                }
            }
        }
        let shown = |slide: &Slide| -> (Uuid, Vec<Role>) {
            let template = theme.template_for(slide).expect("a template");
            (template.id, theme.shown(slide).objects.iter().filter_map(|object| object.role.clone()).collect())
        };
        let [two, one, verse] = STREAM_TEMPLATES.map(|(id, _)| id);
        let both = [Role::primary(), Role::translation()];
        assert_eq!(shown(&slide_with(&both)), (two, both.to_vec()));
        assert_eq!(shown(&slide_with(&both[..1])), (one, vec![Role::primary()]));
        // Named for the main theme, its template isn't here: the one that suits the slide is taken.
        let named = Slide { template: Some(BUILTIN_TEMPLATES[1].0), ..slide_with(&both) };
        assert_eq!(shown(&named), (two, both.to_vec()));
        let roles = [Role::primary(), Role::reference(), Role::translation(), Role::translation_reference()];
        let passage = Slide { template: Some(BIBLE_TEMPLATE), ..slide_with(&roles) };
        assert_eq!(shown(&passage), (verse, vec![Role::primary(), Role::reference()]));
    }

    #[test]
    fn the_blank_template_survives_a_theme_file_and_is_offered_by_other_themes() {
        let theme = Theme::builtin();
        let blank = theme.templates.iter().find(|template| template.id == BLANK_TEMPLATE_ID).unwrap();
        assert_eq!(blank.name, "Blank");
        assert!(blank.boxes.is_empty() && blank.objects.is_empty());
        assert!(blank.free_form && !blank.songs && !blank.bible);

        let saved = Theme::from_json(&theme.to_json()).unwrap();
        let slide = blank.as_slide("Sample");
        assert_eq!(saved.template_for(&slide), Some(blank));

        let other = Theme::builtin_bible();
        assert_eq!(other.slide_templates().filter(|template| template.id == blank.id).count(), 1);
        assert_eq!(other.slide_templates().next(), Some(blank));
        assert!(other.slide_templates().skip(1).eq(&other.templates));
        assert_eq!(other.template_for(&slide), Some(blank));
    }

    #[test]
    fn a_template_text_box_keeps_its_background_and_gradient() {
        let mut theme = Theme::builtin();
        let mut draft = theme.templates[0].as_slide("Words");
        draft.objects[0].fill = Some(Rgba::rgb(20, 40, 80));
        draft.objects[0].gradient = Some(Gradient { kind: GradientKind::Linear, ..Gradient::default() });
        theme.templates[0] = theme.templates[0].with_slide(&draft);
        let loaded = Theme::from_json(&theme.to_json()).unwrap();
        let box_style = &loaded.templates[0].boxes[0];
        assert_eq!(box_style.background, draft.objects[0].fill);
        assert_eq!(box_style.background_gradient, draft.objects[0].gradient);
        let opened = loaded.templates[0].as_slide("Words");
        assert_eq!(opened.objects[0].fill, draft.objects[0].fill);
        assert_eq!(opened.objects[0].gradient, draft.objects[0].gradient);
    }

    #[test]
    fn a_template_goes_to_the_editor_and_back_unchanged_and_edits_change_only_it() {
        let theme = Theme::builtin();
        for template in &theme.templates {
            assert_eq!(&template.with_slide(&template.as_slide("Text")), template);
        }
        let mut slide = theme.templates[0].as_slide("Text");
        slide.objects[1].frame = Some(SlideRect { x: 10.0, y: 20.0, w: 300.0, h: 100.0 });
        let ObjectKind::Text { style, .. } = &mut slide.objects[1].kind else { panic!("a text box") };
        style.size = Some(48.0);
        slide.objects[0].name = "English".to_owned();
        // Two new boxes with one name, given their roles as the editor gives them.
        for _ in 0..2 {
            let mut added = Object::text(Role::primary(), "Text");
            added.name = "Notes".to_owned();
            let taken: Vec<Role> = slide.objects.iter().filter_map(|o| o.role.clone()).collect();
            added.role = Some(theme.templates[0].unused_role(&added.name, &taken));
            slide.objects.push(added);
        }
        let edited = theme.templates[0].with_slide(&slide);
        let translation = edited.style_for(&Role::translation()).unwrap();
        assert_eq!((translation.rect.x, translation.size), (10.0, 48.0));
        assert_eq!(edited.style_for(&Role::primary()).unwrap().label(), "English");
        assert_eq!(edited.boxes.len(), 5);
        assert!(
            edited.style_for(&Role("notes".to_owned())).is_some()
                && edited.style_for(&Role("notes-2".to_owned())).is_some()
        );
        // Removing a box in the editor removes it from the template.
        slide.objects.remove(0);
        assert!(theme.templates[0].with_slide(&slide).style_for(&Role::primary()).is_none());
        // Names come back when the template is opened again.
        let names: Vec<String> = edited.as_slide("Text").objects.iter().map(|o| o.name.clone()).collect();
        assert_eq!(names, ["English", "Translation", "Reference", "Notes", "Notes"]);
    }

    /// A text box with no role, as the Theme Editor leaves one that holds no slide's words.
    fn fixed_text(words: &str) -> Object {
        let mut object = Object::text(Role::primary(), words);
        object.role = None;
        object.name = "Main".to_owned();
        object.frame = Some(SlideRect { x: 100.0, y: 40.0, w: 600.0, h: 90.0 });
        object
    }

    #[test]
    fn a_text_box_with_no_role_is_the_templates_fixed_text_and_never_a_box_named_after_it() {
        let theme = Theme::builtin();
        let two = &theme.templates[0];
        let label = fixed_text("Welcome");
        let mut slide = two.as_slide("Text");
        slide.objects.push(label.clone());
        let edited = two.with_slide(&slide);
        // No box was made of it, whatever its name: the template's boxes are as they were.
        assert_eq!(edited.boxes, two.boxes);
        assert!(edited.style_for(&Role("main".to_owned())).is_none());
        // It is kept with its words and its place, in front of the words (it was put last),
        // carrying a whole look of its own: the Main box's as it was then.
        let [kept] = edited.objects.as_slice() else { panic!("one object") };
        assert!(ThemeTemplate::is_fixed_text(kept));
        let words = |object: &Object| match &object.kind {
            ObjectKind::Text { text, .. } => text.clone(),
            _ => String::new(),
        };
        assert_eq!((kept.id, words(kept).as_str(), kept.frame), (label.id, "Welcome", label.frame));
        assert_eq!(edited.in_front, [label.id]);
        let main = two.style_for(&Role::primary()).unwrap();
        assert_eq!(kept.text_style(), Some(&TextStyle::all(main)));
        // Changing the Main box's look later leaves it as it is.
        let mut restyled = edited.clone();
        restyled.boxes[0].size = 20.0;
        assert_eq!(restyled.text_style(None, kept.text_style().unwrap()).unwrap().size, main.size);
        // To the editor and back, and to a file and back, unchanged.
        assert_eq!(edited.with_slide(&edited.as_slide("Text")), edited);
        let mut saved = theme.clone();
        saved.templates[0] = edited.clone();
        assert_eq!(Theme::from_json(&saved.to_json()).unwrap().templates[0], edited);
        // A song's words never go in it, in the usual look or in a version.
        let song = slide_with(&[Role::primary(), Role::translation()]);
        assert!(edited.roles_left_out([&Role::primary(), &Role::translation()]).is_empty());
        assert_eq!(saved.shown(&song).objects.len(), 2);
        // Fixed text put first, behind the words, sends no shape in front of them: only a box
        // for words behind a shape does.
        let band = Object::shape(crate::Shape::Rectangle);
        let mut behind = two.as_slide("Text");
        behind.objects.insert(0, band.clone());
        behind.objects.insert(0, label.clone());
        let edited = two.with_slide(&behind);
        assert_eq!(edited.objects.iter().map(|o| o.id).collect::<Vec<_>>(), [label.id, band.id]);
        assert!(edited.in_front.is_empty());
        // A template left with fixed text alone still has a look to draw it with.
        let alone = two.with_slide(&Slide::new(vec![label.clone()]));
        assert!(alone.boxes.is_empty() && alone.objects.len() == 1);
        assert!(alone.text_style(None, alone.objects[0].text_style().unwrap()).is_some());
        // Words with a role still wait for their box there, as before.
        assert!(alone.text_style(Some(&Role::translation()), &TextStyle::default()).is_none());
    }

    #[test]
    fn a_new_box_holds_main_or_on_a_bible_template_the_reference_if_main_is_taken() {
        let theme = Theme::builtin();
        let (two, bible) = (&theme.templates[0], &theme.templates[theme.bible_template_index()]);
        assert_eq!(two.new_box_roles().collect::<Vec<_>>(), [Role::primary()]);
        assert_eq!(bible.new_box_roles().collect::<Vec<_>>(), [Role::primary(), Role::reference()]);
    }

    #[test]
    fn a_layouts_shape_with_a_text_box_behind_it_is_kept_in_front_of_the_words() {
        let theme = Theme::builtin();
        let (band, logo) = (Object::shape(crate::Shape::Rectangle), Object::shape(crate::Shape::Ellipse));
        // From the back: the band, the three boxes, the logo.
        let mut slide = theme.templates[0].as_slide("Text");
        slide.objects.insert(0, band.clone());
        slide.objects.push(logo.clone());
        let edited = theme.templates[0].with_slide(&slide);
        assert_eq!(edited.objects.iter().map(|o| o.id).collect::<Vec<_>>(), [band.id, logo.id]);
        assert_eq!(edited.in_front, [logo.id]);
        assert_eq!(edited.objects_on(false).map(|o| o.id).collect::<Vec<_>>(), [band.id]);
        assert_eq!(edited.objects_on(true).map(|o| o.id).collect::<Vec<_>>(), [logo.id]);
        // Back in the editor, in the same order, and saved again unchanged.
        let again = edited.as_slide("Text");
        let ids: Vec<Uuid> = again.objects.iter().map(|o| o.id).collect();
        assert_eq!((ids[0], ids[4], ids.len()), (band.id, logo.id, 5));
        assert_eq!(edited.with_slide(&again), edited);
        // Between two boxes is in front of the words too: a box is behind it.
        slide.objects.swap(2, 4);
        assert_eq!(theme.templates[0].with_slide(&slide).in_front, [logo.id]);
        // With no box behind it, it goes behind the words again.
        let behind = Slide::new(vec![logo.clone(), Object::text(Role::primary(), "Text")]);
        assert!(edited.with_slide(&behind).in_front.is_empty());
        // Written to a file and read back the same; a theme with none in front writes nothing
        // new, and an id no object has draws nothing.
        let mut saved = theme.clone();
        saved.templates[0] = edited.clone();
        assert_eq!(Theme::from_json(&saved.to_json()), Ok(saved.clone()));
        assert!(!theme.to_json().contains("in_front"));
        saved.templates[0].in_front.push(Uuid::from_u128(5));
        assert_eq!(saved.templates[0].objects_on(true).count(), 1);
        // A copy of the template keeps its shapes where they were.
        let at = saved.add_template(0);
        assert_eq!(saved.templates[at].objects_on(true).map(|o| o.id).collect::<Vec<_>>(), [logo.id]);
    }

    #[test]
    fn templates_are_added_as_copies_and_removed_but_never_all() {
        let mut theme = Theme::builtin();
        let at = theme.add_template(0);
        assert_eq!((at, theme.templates.len()), (1, 5));
        assert_eq!(theme.templates[1].boxes, theme.templates[0].boxes);
        assert_ne!(theme.templates[1].id, theme.templates[0].id);
        assert_eq!(theme.templates[1].name, "Template 5");
        // A copy of the Bible template is not a second Bible template.
        let bible = theme.bible_template_index();
        let copy = theme.add_template(bible);
        assert!(!theme.templates[copy].bible && theme.templates[bible].bible);
        assert!(theme.remove_template(copy));
        assert!(theme.remove_template(1));
        assert!(theme.remove_template(1));
        assert!(theme.remove_template(1));
        assert!(theme.remove_template(1));
        assert!(!theme.remove_template(0));
        assert_eq!(theme.templates.len(), 1);
    }

    #[test]
    fn songs_pick_among_templates_for_songs_and_bible_slides_get_the_bible_template() {
        let theme = Theme::builtin();
        let words =
            |roles: &[Role]| Slide::new(roles.iter().map(|role| Object::text(role.clone(), "x".to_owned())).collect());
        // A song never lands on the Bible template, though it has the boxes for it.
        let song = words(&[Role::primary(), Role::translation()]);
        assert_eq!(theme.template_for(&song).unwrap().name, "Two languages");
        let one = words(&[Role::primary()]);
        assert_eq!(theme.template_for(&one).unwrap().name, "One language");
        // A Bible slide asks for the theme's Bible template, whatever is on it.
        let verse = Slide { template: Some(BIBLE_TEMPLATE), ..words(&[Role::primary()]) };
        assert_eq!(theme.template_for(&verse).unwrap().name, "Bible");
        // A theme without one picks for it among all its templates.
        let mut plain = theme.clone();
        plain.templates.retain(|template| !template.bible);
        assert_eq!(plain.template_for(&verse).unwrap().name, "One language");
        // Another template made the Bible one: only it is.
        let mut moved = theme.clone();
        moved.set_bible_template(0);
        assert_eq!(moved.bible_template().unwrap().name, "Two languages");
        assert_eq!(moved.templates.iter().filter(|t| t.bible).count(), 1);
        // A theme saved before templates said what they were for: all are for songs.
        let old: ThemeTemplate =
            serde_json::from_str(r#"{"id":"00000000-0000-0000-0000-000000000009","name":"Old","boxes":[]}"#).unwrap();
        assert!(old.songs && !old.bible);
    }

    #[test]
    fn a_change_to_one_look_is_followed_by_another_without_disturbing_the_rest() {
        let theme = Theme::builtin();
        let main = theme.style_for(&Role::primary()).unwrap().clone();
        let mut translation = theme.style_for(&Role::translation()).unwrap().clone();
        let own_colour = translation.fill;
        let mut changed = main.clone();
        changed.italic = true;
        changed.size = 120.0;
        translation.follow_change(&main, &changed);
        // What changed is taken; its own colour, place and role are kept.
        assert!(translation.italic);
        assert_eq!(translation.size, 120.0);
        assert_eq!(translation.fill, own_colour);
        assert_eq!(translation.role, Role::translation());
        assert_eq!(translation.rect, theme.style_for(&Role::translation()).unwrap().rect);
    }

    #[test]
    fn line_transforms_change_only_how_text_is_drawn() {
        let text = "Light rises\nover  the hills";
        assert_eq!(LineTransform::None.apply(text), text);
        assert_eq!(LineTransform::RemoveLineReturns.apply(text), "Light rises over the hills");
        assert_eq!(LineTransform::OneWordPerLine.apply(text), "Light\nrises\nover\nthe\nhills");
        assert_eq!(LineTransform::OneCharacterPerLine.apply("a b\nв"), "a\nb\nв");
    }

    #[test]
    fn title_case_keeps_small_words_low_and_start_case_does_not() {
        assert_eq!(Caps::TitleCase.apply("the joy of the lord"), "The Joy of the Lord");
        assert_eq!(Caps::StartCase.apply("the joy of the lord"), "The Joy Of The Lord");
        assert_eq!(Caps::TitleCase.apply("light of the world\nand of the sea"), "Light of the World\nAnd of the Sea");
        assert_eq!(LineTransform::ReplaceLineReturns.apply("One line\n\nTwo line\n"), "One line / Two line");
    }

    #[test]
    fn capitalisation_changes_only_how_text_is_drawn() {
        assert_eq!(Caps::None.apply("Свет rises"), "Свет rises");
        assert_eq!(Caps::AllCaps.apply("Свет rises"), "СВЕТ RISES");
        assert_eq!(Caps::Lowercase.apply("Свет RISES"), "свет rises");
        assert_eq!(Caps::TitleCase.apply("i don't KNOW\nсвет встаёт"), "I Don't Know\nСвет Встаёт");
    }

    #[test]
    fn new_style_settings_are_kept_only_where_they_differ_from_the_theme() {
        let theme = Theme::builtin();
        let base = theme.style_for(&Role::primary()).unwrap();
        let mut wanted = base.clone();
        wanted.valign = VAlign::Bottom;
        wanted.underline = true;
        wanted.shadow_look.offset = 3.0;
        let own = TextStyle::between(base, &wanted);
        assert_eq!(own.valign, Some(VAlign::Bottom));
        assert_eq!(own.underline, Some(true));
        assert_eq!(own.shadow_look.map(|s| s.offset), Some(3.0));
        assert_eq!((own.caps, own.strike, own.size), (None, None, None));
        assert_eq!(own.over(base), wanted);
        // An old file with none of these fields still reads, and looks as the theme has it.
        let old: TextStyle = serde_json::from_str("{\"size\": 80.0}").unwrap();
        assert_eq!(old.over(base).valign, VAlign::Middle);
        assert_eq!((old.over(base).line_height, old.over(base).letter_spacing), (LINE_HEIGHT, 0.0));
    }

    #[test]
    fn spacing_is_kept_only_where_changed_and_survives_the_file() {
        let base = Theme::builtin().templates[0].boxes[0].clone();
        let wanted =
            BoxStyle { line_height: 1.6, letter_spacing: 4.0, margins: [10.0, 20.0, 10.0, 0.0], ..base.clone() };
        let own = TextStyle::between(&base, &wanted);
        assert_eq!(own.line_height, Some(1.6));
        assert_eq!(own.margins, Some([10.0, 20.0, 10.0, 0.0]));
        assert_eq!(own.size, None);
        assert_eq!(own.over(&base), wanted);
        let again: TextStyle = serde_json::from_str(&serde_json::to_string(&own).unwrap()).unwrap();
        assert_eq!(again, own);
        // A box style from a file written before spacing could be set reads with the usual spacing.
        let mut json = serde_json::to_value(&base).unwrap();
        for field in ["line_height", "letter_spacing", "margins"] {
            json.as_object_mut().unwrap().remove(field);
        }
        let old: BoxStyle = serde_json::from_value(json).unwrap();
        assert_eq!((old.line_height, old.letter_spacing, old.margins), (LINE_HEIGHT, 0.0, [0.0; 4]));
        // A change to spacing made on one box is carried to another.
        let mut other = Theme::builtin().templates[0].boxes[1].clone();
        other.follow_change(&base, &wanted);
        assert_eq!((other.line_height, other.letter_spacing), (1.6, 4.0));
    }

    /// With several boxes picked, a change to one is carried to the others by `follow_change`:
    /// every setting a box can have of its own has to be among those it carries.
    #[test]
    fn every_setting_of_a_look_is_carried_to_the_other_boxes() {
        let base = Theme::builtin().templates[0].boxes[0].clone();
        let kind = GradientKind::Linear;
        let wanted = BoxStyle {
            paragraph_spacing: 12.0,
            baseline: -6.0,
            gradient: Gradient { kind, ..Gradient::default() },
            ..base.clone()
        };
        let mut other = Theme::builtin().templates[0].boxes[1].clone();
        let own_colour = other.fill;
        other.follow_change(&base, &wanted);
        assert_eq!((other.paragraph_spacing, other.baseline, other.gradient.kind), (12.0, -6.0, kind));
        assert_eq!(other.fill, own_colour, "what was not changed stays");
    }

    #[test]
    fn the_fonts_a_song_uses_are_listed_once_each() {
        let theme = Theme::builtin();
        let mut song = crate::parse_song_text("S", "A\n--\nБ\n\nC\n");
        assert_eq!(fonts_used(&song, &theme), vec![theme.templates[0].boxes[0].font_family.clone()]);
        let crate::ObjectKind::Text { style, .. } = &mut song.groups[0].slides[1].objects[0].kind else {
            panic!("a text object")
        };
        style.font_family = Some("Georgia".to_owned());
        assert_eq!(
            fonts_used(&song, &theme),
            vec!["Georgia".to_owned(), theme.templates[0].boxes[0].font_family.clone()]
        );
        assert!(fonts_used(&crate::parse_song_text("S", ""), &theme).is_empty());
        // A font given to a few words counts too.
        let crate::ObjectKind::Text { spans, .. } = &mut song.groups[0].slides[0].objects[0].kind else {
            panic!("a text object")
        };
        *spans = vec![crate::TextSpan::new(
            0,
            1,
            crate::SpanStyle { font_family: Some("Palatino".to_owned()), ..crate::SpanStyle::default() },
        )];
        assert!(fonts_used(&song, &theme).contains(&"Palatino".to_owned()));
    }

    #[test]
    fn missing_fonts_are_those_this_computer_does_not_have() {
        let used = vec!["Georgia".to_owned(), "Helvetica Neue".to_owned(), "Brand Sans".to_owned()];
        let installed = vec!["georgia".to_owned(), "Helvetica Neue".to_owned(), "Arial".to_owned()];
        assert_eq!(missing_fonts(&used, &installed), vec!["Brand Sans".to_owned()]);
        assert!(missing_fonts(&[], &installed).is_empty());
        assert_eq!(missing_fonts(&used, &[]).len(), 3);
    }

    #[test]
    fn an_unset_style_is_exactly_the_theme() {
        let theme = Theme::builtin();
        let base = &theme.templates[0].boxes[1];
        assert_eq!(TextStyle::default().over(base), *base);
        assert!(TextStyle::default().is_default());
    }

    #[test]
    fn only_what_was_changed_is_kept_and_the_rest_still_follows_the_theme() {
        let mut theme = Theme::builtin();
        let base = theme.templates[0].boxes[0].clone();
        let mut wanted = base.clone();
        wanted.fill = Rgba::rgb(255, 0, 0);
        wanted.size = 20.0;
        let own = TextStyle::between(&base, &wanted);
        assert_eq!(own, TextStyle { fill: Some(Rgba::rgb(255, 0, 0)), size: Some(20.0), ..TextStyle::default() });
        assert_eq!(own.over(&base), BoxStyle { min_size: 20.0, ..wanted });
        // The theme changes its font: the object follows, and keeps its own colour and size.
        theme.templates[0].boxes[0].font_family = "Another".to_owned();
        let drawn = theme.text_style(Some(&Role::primary()), &own).unwrap();
        assert_eq!((drawn.font_family.as_str(), drawn.fill, drawn.size), ("Another", Rgba::rgb(255, 0, 0), 20.0));
    }

    #[test]
    fn an_object_without_a_known_role_uses_the_main_style() {
        let theme = Theme::builtin();
        let none = theme.text_style(None, &TextStyle::default()).unwrap();
        let unknown = theme.text_style(Some(&Role("notes".to_owned())), &TextStyle::default()).unwrap();
        assert_eq!(none, theme.templates[0].boxes[0]);
        assert_eq!(unknown, theme.templates[0].boxes[0]);
    }

    /// The roles of a third language's words and reference on a Bible slide, as boxes named
    /// "Spanish" and "Spanish reference" give them.
    fn spanish() -> (Role, Role) {
        (Role("spanish".to_owned()), Role("spanish-reference".to_owned()))
    }

    /// A passage in three languages as the Bible page makes it: every translation's words, then
    /// the references.
    fn three_languages() -> Slide {
        let (words, reference) = spanish();
        let objects = [
            (Role::primary(), "Words of the first"),
            (Role::translation(), "Words of the second"),
            (words, "Words of the third"),
            (Role::reference(), "First 1:1"),
            (Role::translation_reference(), "Second 1:1"),
            (reference, "Third 1:1"),
        ];
        let objects = objects.into_iter().map(|(role, words)| Object::text(role, words)).collect();
        Slide { template: Some(BIBLE_TEMPLATE), ..Slide::new(objects) }
    }

    /// A lower-third theme made from the built-in Bible theme: two languages, each with its
    /// reference (4 boxes), and with `third` a third language with its reference too (6 boxes).
    fn lower_third(third: bool) -> Theme {
        let mut theme = Theme::builtin_bible();
        theme.name = "Lower third".to_owned();
        let template = &mut theme.templates[0];
        assert_eq!(template.boxes.len(), 4);
        if third {
            let (words, reference) = spanish();
            let more = [(Role::translation(), words), (Role::translation_reference(), reference)]
                .map(|(like, role)| BoxStyle { role, ..template.style_for(&like).unwrap().clone() });
            template.boxes.extend(more);
        }
        theme
    }

    /// A theme of one template with only a main box.
    fn main_only() -> Theme {
        let mut theme = Theme::builtin();
        let main = theme.templates[1].style_for(&Role::primary()).unwrap().clone();
        theme.templates = vec![ThemeTemplate { boxes: vec![main], ..theme.templates[1].clone() }];
        theme
    }

    /// The roles of a slide's objects, in order ("none" for an object without one).
    fn roles_of(slide: &Slide) -> Vec<&str> {
        slide.objects.iter().map(|object| object.role.as_ref().map_or("none", |role| role.0.as_str())).collect()
    }

    fn roles_in(slide: &Slide) -> impl Iterator<Item = &Role> {
        slide.objects.iter().filter_map(|object| object.role.as_ref())
    }

    /// A song's first slide: its words, and their translation.
    fn song_slide() -> Slide {
        let song = crate::parse_song_text("S", "Words\n--\nPalabras\n");
        let slide = song.groups[0].slides[0].clone();
        assert_eq!(roles_of(&slide), ["primary", "translation"]);
        slide
    }

    #[test]
    fn a_language_a_screens_template_has_no_box_for_is_not_drawn_there() {
        let passage = three_languages();
        let (words, reference) = spanish();
        // Two languages, each with its reference: the third language's words and reference are
        // left off, not drawn in the main language's box over its words.
        let four = lower_third(false);
        let template = four.template_for(&passage).unwrap();
        assert_eq!(template.boxes.len(), 4);
        assert_eq!(template.roles_left_out(roles_in(&passage)), [words, reference]);
        let shown = four.shown(&passage);
        assert_eq!(roles_of(&shown), ["primary", "translation", "reference", "translation-reference"]);
        assert!(shown.objects.iter().all(|object| passage.objects.contains(object)), "the rest as they were");
        assert_eq!((shown.id, shown.template), (passage.id, passage.template));
        // A screen whose template has a box for each of the six draws the slide as it is.
        let six = lower_third(true);
        assert_eq!(six.template_for(&passage).unwrap().boxes.len(), 6);
        assert!(matches!(six.shown(&passage), Cow::Borrowed(_)));
    }

    #[test]
    fn a_songs_translation_is_not_drawn_on_a_screen_whose_template_has_only_a_main_box() {
        let song = song_slide();
        assert_eq!(roles_of(&main_only().shown(&song)), ["primary"]);
        // The built-in theme has a box for it: both are drawn.
        assert!(matches!(Theme::builtin().shown(&song), Cow::Borrowed(_)));
    }

    /// GitHub #3: a lower third for NDI made from a copy of the main theme, its song templates'
    /// boxes deleted and a text box of the person's own added in their place (named "Main", as
    /// the Objects list then shows it, though its role is its own). The translation fell in the
    /// same box as the main words and was drawn over them, and the Theme Editor said nothing.
    #[test]
    fn a_songs_translation_is_not_drawn_over_the_main_words_in_a_box_of_the_templates_own() {
        let song = song_slide();
        let mut lower = Theme::builtin();
        lower.id = Uuid::from_u128(33);
        let place = SlideRect { x: 120.0, y: 980.0, w: 1680.0, h: 100.0 };
        for (at, template) in lower.templates.iter_mut().enumerate().filter(|(_, template)| template.songs) {
            let mut own = template.style_for(&Role::primary()).unwrap().clone();
            own.role = template.unused_role("Text 2", &[]);
            own.name = Some("Main".to_owned());
            own.rect = place;
            // The first keeps its Reference box, the other has the box alone.
            template.boxes.retain(|style| at == 0 && style.role == Role::reference());
            template.boxes.push(own);
        }
        for template in lower.templates.iter().filter(|template| template.songs) {
            let mut named = song.clone();
            named.template = Some(template.id);
            for slide in [&song, &named] {
                // The main words go in the box, and the translation is left out, on the screens
                // and in what the Theme Editor says.
                assert_eq!(roles_of(&lower.shown(slide)), ["primary"], "{}", template.name);
                assert_eq!(lower.place_on(slide, Some(&Role::primary())), place);
                assert_eq!(lower.left_out_of(slide).unwrap().1, [Role::translation()]);
            }
        }
        // Words in one language go in the box as ever.
        let alone = crate::parse_song_text("S", "Words alone\n");
        assert!(matches!(lower.shown(&alone.groups[0].slides[0]), Cow::Borrowed(_)));
        // A translation moved to a place of its own on the slide still shows there.
        let mut moved = song.clone();
        moved.objects[1].frame = Some(SlideRect { x: 120.0, y: 610.0, w: 1680.0, h: 320.0 });
        assert!(matches!(lower.shown(&moved), Cow::Borrowed(_)));
        // The main words keep the box even moved away, hidden or empty on the slide, as they keep
        // a Main box: the translation never falls into it.
        let mut main_away = song.clone();
        main_away.objects[0].frame = Some(SlideRect { x: 120.0, y: 100.0, w: 1680.0, h: 300.0 });
        let mut main_hidden = song.clone();
        main_hidden.objects[0].hidden = true;
        let mut main_empty = song.clone();
        main_empty.objects[0].set_text("");
        for slide in [&main_away, &main_hidden, &main_empty] {
            assert_eq!(roles_of(&lower.shown(slide)), ["primary"]);
            assert_eq!(roles_of(&main_only().shown(slide)), ["primary"], "as under a Main box");
        }
        // The main screen, with the built-in theme, shows both as before.
        assert!(matches!(Theme::builtin().shown(&song), Cow::Borrowed(_)));
    }

    #[test]
    fn words_with_no_role_always_show_as_they_did() {
        // A text box a person added to the slide, among words that are left out.
        let mut added = Object::text(Role::primary(), "A box of my own");
        added.role = None;
        let mut passage = three_languages();
        passage.objects.push(added.clone());
        let four = lower_third(false);
        let shown = four.shown(&passage);
        assert_eq!(roles_of(&shown), ["primary", "translation", "reference", "translation-reference", "none"]);
        // In the main box's place and look, as ever.
        let template = four.template_for(&passage).unwrap();
        assert_eq!(template.box_for(None), template.style_for(&Role::primary()));
        // A slide of nothing but such boxes is drawn as it is under any theme.
        let mut placed = added.clone();
        placed.frame = Some(SlideRect { x: 10.0, y: 10.0, w: 300.0, h: 100.0 });
        let own = Slide::new(vec![added, placed]);
        for theme in [Theme::builtin(), Theme::builtin_bible(), four, main_only()] {
            assert!(matches!(theme.shown(&own), Cow::Borrowed(_)), "{}", theme.name);
        }
    }

    #[test]
    fn a_template_with_no_boxes_leaves_nothing_out_and_a_box_of_its_own_holds_the_main_words() {
        let song = song_slide();
        let passage = three_languages();
        // A template with no boxes at all: nothing is left out, as before.
        let mut empty = Theme::builtin();
        empty.templates = vec![ThemeTemplate { boxes: Vec::new(), ..empty.templates[0].clone() }];
        for slide in [&song, &passage] {
            let template = empty.template_for(slide).unwrap();
            assert!(template.roles_left_out(roles_in(slide)).is_empty());
            assert!(matches!(empty.shown(slide), Cow::Borrowed(_)));
        }
        // A plain one whose only box has a name of its own (no Main box): words in one language
        // go in it, as before (GitHub #3 has the same with two languages).
        let mut plain = main_only();
        plain.templates[0].boxes[0].role = Role("lyrics".to_owned());
        let in_one = crate::parse_song_text("S", "Words alone\n");
        assert!(matches!(plain.shown(&in_one.groups[0].slides[0]), Cow::Borrowed(_)));
        assert_eq!(plain.place_on(&song, Some(&Role::primary())), plain.templates[0].boxes[0].rect);
        // A Bible passage drawn with it shows its first translation only: the other
        // translations and every reference, which would fall in the same box, are left off.
        let (words, reference) = spanish();
        let left_off = [Role::translation(), words, Role::reference(), Role::translation_reference(), reference];
        assert_eq!(roles_of(&plain.shown(&passage)), ["primary"]);
        assert_eq!(plain.left_out_of(&passage).unwrap().1, left_off);
        let mut verse = slide_with(&[Role::primary(), Role::reference()]);
        verse.template = Some(BIBLE_TEMPLATE);
        assert_eq!(roles_of(&plain.shown(&verse)), ["primary"], "one translation loses its reference");
        assert_eq!(plain.left_out_of(&verse).unwrap().1, [Role::reference()]);
        // A box added for words left off (the Theme Editor's Add a Box) brings them back.
        let mut with_reference = plain.clone();
        let lyrics = with_reference.templates[0].boxes[0].clone();
        with_reference.templates[0].boxes.push(BoxStyle { role: Role::reference(), ..lyrics });
        assert!(matches!(with_reference.shown(&verse), Cow::Borrowed(_)));
        assert_eq!(roles_of(&with_reference.shown(&passage)), ["primary", "reference"]);
        // A theme from a file written before free templates draws every song slide as before.
        let boxes = serde_json::to_value(&Theme::builtin().templates[0].boxes).unwrap();
        let file = serde_json::json!({
            "format": "softpresenter-theme",
            "version": 1,
            "theme": { "id": "cc15f92e-1009-4005-a005-c60a8a341f8a", "name": "Old", "boxes": boxes }
        });
        let old = Theme::from_json(&file.to_string()).unwrap();
        let alone = crate::parse_song_text("S", "Words alone\n");
        for slide in [&song, &alone.groups[0].slides[0]] {
            assert!(matches!(old.shown(slide), Cow::Borrowed(_)));
        }
    }

    /// The theme with its first template's Main box deleted and a box of the person's own added
    /// after the others, as the Theme Editor leaves it.
    fn main_replaced(mut theme: Theme) -> (Theme, SlideRect) {
        let template = &mut theme.templates[0];
        let mut added = template.style_for(&Role::primary()).unwrap().clone();
        template.boxes.retain(|style| style.role != Role::primary());
        added.role = template.unused_role("Verse Text", &[]);
        added.rect = SlideRect { x: 200.0, y: 300.0, w: 1500.0, h: 400.0 };
        template.boxes.push(added.clone());
        (theme, added.rect)
    }

    #[test]
    fn a_template_whose_main_box_was_replaced_shows_the_main_words_in_the_new_box() {
        // A Bible template whose Reference box comes first: a verse with its reference, and a
        // passage in two languages, show every line, the verse in the box that took Main's place.
        let (bible, added) = main_replaced(Theme::builtin_bible());
        assert_eq!(bible.templates[0].boxes[0].role, Role::reference());
        let mut one = slide_with(&[Role::primary(), Role::reference()]);
        one.template = Some(BIBLE_TEMPLATE);
        let mut two = slide_with(&[Role::primary(), Role::translation(), Role::reference()]);
        two.objects.push(Object::text(Role::translation_reference(), "Second 1:1"));
        two.template = Some(BIBLE_TEMPLATE);
        for slide in [&one, &two] {
            assert!(bible.template_for(slide).unwrap().roles_left_out(roles_in(slide)).is_empty());
            assert!(matches!(bible.shown(slide), Cow::Borrowed(_)), "{:?}", roles_of(slide));
            assert_eq!(bible.place_on(slide, Some(&Role::primary())), added);
        }
        // A third language has no box, and the new one is taken: it is left off, not drawn over
        // the verse.
        let three = three_languages();
        let shown = bible.shown(&three);
        assert_eq!(roles_of(&shown), ["primary", "translation", "reference", "translation-reference"]);
        // A song in two languages under the two-language template, its Main box replaced.
        let (songs, added) = main_replaced(Theme::builtin());
        let mut song = song_slide();
        song.template = Some(songs.templates[0].id);
        assert!(matches!(songs.shown(&song), Cow::Borrowed(_)));
        assert_eq!(songs.place_on(&song, Some(&Role::primary())), added);
        // With no box of its own to go to, the main words still never go over the translation.
        let mut no_new = songs.clone();
        no_new.templates[0].boxes.pop();
        assert_eq!(roles_of(&no_new.shown(&song)), ["translation"]);
    }

    #[test]
    fn the_theme_a_slide_is_made_under_still_shows_all_it_showed() {
        // Songs in one language and two, one with a reference as an imported song may have, and
        // Bible passages as the Bible page makes them, under the built-in themes on the main
        // screen: nothing is left out.
        let builtin = Theme::builtin();
        let song = crate::parse_song_text("S", "Words\n--\nPalabras\n\nWords alone\n");
        let with_reference = slide_with(&[Role::primary(), Role::translation(), Role::reference()]);
        let mut passage = slide_with(&[Role::primary(), Role::translation(), Role::reference()]);
        passage.objects.push(Object::text(Role::translation_reference(), "Second 1:1"));
        passage.template = Some(BIBLE_TEMPLATE);
        let mut one = slide_with(&[Role::primary(), Role::reference()]);
        one.template = Some(BIBLE_TEMPLATE);
        let slides = song.slides().map(|(_, slide)| slide).chain([&with_reference, &passage, &one]);
        for slide in slides {
            for theme in [&builtin, &Theme::builtin_bible()] {
                assert!(matches!(theme.shown(slide), Cow::Borrowed(_)), "{:?} under {}", roles_of(slide), theme.name);
            }
        }
        // Words with a role the template has no box for and a place of their own (a box moved on
        // the slide, a prop, a message) were never put in another's box: they only take the main
        // box's look. They stay, with that look.
        let (words, reference) = spanish();
        let mut moved = three_languages();
        for object in &mut moved.objects {
            if object.role == Some(words.clone()) || object.role == Some(reference.clone()) {
                object.frame = Some(SlideRect { x: 100.0, y: 900.0, w: 800.0, h: 100.0 });
            }
        }
        let four = lower_third(false);
        assert!(matches!(four.shown(&moved), Cow::Borrowed(_)));
        let look = four.text_style_on(&moved, Some(&words), &TextStyle::default()).unwrap();
        assert_eq!(look, *four.templates[0].style_for(&Role::primary()).unwrap());
    }

    #[test]
    fn boxes_dragged_off_the_screen_still_hold_their_words_and_are_no_longer_needed() {
        let passage = three_languages();
        let (words, reference) = spanish();
        // The way round it until now: boxes for the third language, dragged off the screen.
        let mut dragged = lower_third(true);
        let off = SlideRect { x: 2400.0, y: 1200.0, w: 600.0, h: 100.0 };
        for style in &mut dragged.templates[0].boxes {
            if style.role == words || style.role == reference {
                style.rect = off;
            }
        }
        assert!(matches!(dragged.shown(&passage), Cow::Borrowed(_)));
        assert_eq!(dragged.place_on(&passage, Some(&words)), off);
        assert_eq!(dragged.place_on(&passage, Some(&reference)), off);
        // Without them, the third language is left off all the same.
        let shown = lower_third(false).shown(&passage);
        assert!(!roles_of(&shown).contains(&"spanish") && !roles_of(&shown).contains(&"spanish-reference"));
    }

    #[test]
    fn theme_and_song_files_read_as_they_are_and_are_drawn_by_the_rule_with_no_change() {
        // The shipped Bible theme reads, and writes back, as its file is: nothing is added to it.
        let file = include_str!("../themes/bible.sptheme");
        let value = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap();
        assert_eq!(value(&Theme::from_json(file).unwrap().to_json()), value(file));
        // A song file with words in a third box reads, and writes back, as it was; on a screen
        // with the built-in theme they are left off, with nothing changed in either file.
        let mut song = crate::parse_song_text("S", "Words\n--\nPalabras\n");
        song.groups[0].slides[0].objects.push(Object::text(spanish().0, "Third words"));
        let text = crate::format::to_json(&song);
        let read = crate::format::from_json(&text).unwrap();
        assert_eq!(crate::format::to_json(&read), text);
        assert_eq!(read.groups[0].slides[0], song.groups[0].slides[0]);
        assert_eq!(roles_of(&Theme::builtin().shown(&read.groups[0].slides[0])), ["primary", "translation"]);
    }

    #[test]
    fn the_roles_a_template_leaves_out_are_listed_once_in_their_order() {
        let template = &lower_third(false).templates[0];
        let (words, reference) = spanish();
        let in_use = [Role::primary(), words.clone(), Role::reference(), reference.clone(), words.clone()];
        assert_eq!(template.roles_left_out(&in_use), [words.clone(), reference]);
        assert!(template.roles_left_out(&[Role::primary(), Role::translation()]).is_empty());
        // Words alone with no box of their own go in the Main box, which no other words have:
        // nothing is left out.
        assert!(template.roles_left_out(&[words]).is_empty());
        assert!(template.roles_left_out(std::iter::empty()).is_empty());
    }
}
