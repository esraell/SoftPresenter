//! Old Windows pictures: WMF and EMF files. Each is a list of drawing steps for the Windows of its day,
//! written as records. This reads one into a [`Drawing`]: no file, no screen, and nothing of who asks.
//!
//! **Whole or not at all.** A record that draws something this can't draw refuses the file, and says
//! which record it was; so what comes out is never half a picture. Records that draw nothing are named
//! one by one, and one that isn't named refuses too.
//!
//! Of both it reads lines, forms, words and bitmaps; of EMF the plain records, not the newer ones some
//! have beside them (EMF+). The formats are described in Microsoft's MS-WMF and MS-EMF.
//!
//! **A file is anybody's.** Every length is checked against what is left of the file, no size it says
//! reserves memory, and what one may ask for is counted.

mod bitmap;
mod canvas;
mod emf;
mod letters;
#[cfg(test)]
mod tests;
mod wmf;

use std::sync::Arc;

pub use bitmap::Bitmap;

/// The largest file read.
pub const LARGEST: usize = 32 * 1024 * 1024;
const MOST_RECORDS: usize = 200_000;
const MOST_SAVED: usize = 64;
/// The dots of all its bitmaps together.
const MOST_DOTS: usize = 4096 * 4096;
/// The most [work](Drawing::work) of a drawing. (Lines 250,000 times as long as the frame is wide took 8 s
/// to paint, and 2.3 GB.)
const MOST_WORK: f64 = 1_000.0;

/// What a file draws, step by step, in its frame: 0 to 1 across and down.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    pub steps: Vec<Step>,
    /// How wide its frame is for each of its height.
    pub shape: f64,
    /// What it asks of a painter: 1 for a step over the whole frame, and for lines ten times as long as
    /// the frame is wide.
    pub work: f64,
}

/// Boxes something is drawn within (left, top, right, bottom); `None` for the whole frame.
pub type Cut = Option<Arc<Vec<[f64; 4]>>>;

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// A bitmap over the box `at` (left, top, right, bottom), as it is to be seen.
    Bitmap {
        at: [f64; 4],
        bitmap: Bitmap,
        cut: Cut,
    },
    /// A path, filled, with a line along it, or both.
    Form {
        path: Vec<Go>,
        fill: Option<Fill>,
        line: Option<Line>,
        cut: Cut,
    },
    Words(Words),
}

/// A piece of a path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Go {
    To([f64; 2]),
    Line([f64; 2]),
    /// A curve: the two places that pull it, and where it ends.
    Curve([[f64; 2]; 3]),
    Close,
}

impl Go {
    fn points(&self) -> &[[f64; 2]] {
        match self {
            Go::To(at) | Go::Line(at) => std::slice::from_ref(at),
            Go::Curve(all) => all,
            Go::Close => &[],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fill {
    pub colour: [u8; 3],
    /// Whether what the path goes round twice the same way is filled, or is a hole.
    pub winding: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub colour: [u8; 3],
    /// Of the frame's width; 0 is the thinnest line there is.
    pub width: f64,
    /// Lines and gaps, in widths of the line; none for a whole one.
    pub dashes: Vec<f64>,
    pub ends: Ends,
    pub corners: Corners,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ends {
    #[default]
    Round,
    /// Half the line's width beyond its end.
    Square,
    Flat,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Corners {
    #[default]
    Round,
    Cut,
    Pointed,
}

/// Words on one line.
#[derive(Clone, Debug, PartialEq)]
pub struct Words {
    pub at: [f64; 2],
    pub words: String,
    /// How far on from each letter the next one is, of the frame's width; `None` as the typeface has it.
    pub steps: Option<Vec<f64>>,
    pub high: High,
    /// Which side of the words, and which height of the line, `at` is.
    pub across: Across,
    pub down: Down,
    /// In radians, with the clock.
    pub turned: f64,
    pub face: String,
    pub weight: u16,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub colour: [u8; 3],
    pub behind: Option<[u8; 3]>,
    pub cut: Cut,
}

/// How large words are, of the frame's height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum High {
    /// The size of the letters.
    Letters(f64),
    /// From the top of the line to its bottom.
    Line(f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Across {
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Down {
    Top,
    Baseline,
    Bottom,
}

impl Drawing {
    /// The bitmap of a drawing that is one and nothing else, filling its frame: a picture with its own
    /// dots, which needn't be drawn.
    pub fn one_bitmap(&self) -> Option<&Bitmap> {
        let [Step::Bitmap { at, bitmap, cut: None }] = &self.steps[..] else { return None };
        // (Some say their frame a few dots smaller or larger.)
        at.iter().zip([0.0, 0.0, 1.0, 1.0]).all(|(is, whole)| (is - whole).abs() <= 0.01).then_some(bitmap)
    }
}

/// Why a file isn't read. It says nothing of what is in the file but numbers, so that it can be logged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused {
    pub format: Format,
    /// The kind of the record it ended at; `None` for the file's head.
    pub record: Option<u32>,
    pub why: Why,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Wmf,
    Emf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Its parts aren't where it says.
    Damaged,
    /// A record that can't be drawn, or one that asks for what can't be.
    NotDrawn,
    /// A bitmap mixed with what is behind it in this way (its raster operation).
    Mixing(u32),
    /// A bitmap of this many bits a dot, packed in this way.
    Bits {
        bits: u16,
        packing: u32,
    },
    /// Words in letters that can't be told, or that aren't written one after the other.
    Letters,
    /// More than any picture has.
    TooMuch,
    /// It draws nothing.
    Empty,
    Stopped,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:?}", self.format)?;
        if let Some(record) = self.record {
            write!(f, " record {record:#06x}")?;
        }
        match self.why {
            Why::Mixing(how) => write!(f, ": Mixing({how:#010x})"),
            why => write!(f, ": {why:?}"),
        }
    }
}

/// Which of the two a file is, by its first bytes: its name may say the other.
pub fn format_of(bytes: &[u8]) -> Option<Format> {
    let at = |from: usize| u32_at(bytes, from);
    if at(0) == Some(1) && at(40) == Some(emf::SIGNATURE) {
        Some(Format::Emf)
    } else {
        wmf::is_one(bytes).then_some(Format::Wmf)
    }
}

/// Reads a file; `None` for one that is neither. `stop` is asked again and again, and ends it.
pub fn read(bytes: &[u8], stop: &dyn Fn() -> bool) -> Option<Result<Drawing, Refused>> {
    let format = format_of(bytes)?;
    let refused = |(record, why)| Refused { format, record, why };
    if bytes.len() > LARGEST {
        return Some(Err(refused((None, Why::TooMuch))));
    }
    let read = match format {
        Format::Wmf => wmf::read(bytes, stop),
        Format::Emf => emf::read(bytes, stop),
    };
    Some(read.map_err(refused).and_then(|(steps, shape)| {
        match steps.is_empty() {
            true => Err(refused((None, Why::Empty))),
            // (A frame a hundred times as wide as high, or the other way, is no picture's.)
            false if !(0.01..=100.0).contains(&shape) => Err(refused((None, Why::Damaged))),
            false => Some(work_of(&steps, shape))
                .filter(|work| *work <= MOST_WORK)
                .map(|work| Drawing { steps, shape, work })
                .ok_or(refused((None, Why::TooMuch))),
        }
    }))
}

fn work_of(steps: &[Step], shape: f64) -> f64 {
    let area = |[x0, y0, x1, y1]: [f64; 4]| (x1.min(1.0) - x0.max(0.0)).max(0.0) * (y1.min(1.0) - y0.max(0.0)).max(0.0);
    // (What is beyond the frame isn't painted.)
    let far = |from: [f64; 2], to: [f64; 2]| (to[0] - from[0]).abs().min(1.0) + (to[1] - from[1]).abs().min(1.0);
    let mut before: Option<&Arc<Vec<[f64; 4]>>> = None;
    let mut all = 0.0;
    for step in steps {
        let (Step::Bitmap { cut, .. } | Step::Form { cut, .. } | Step::Words(Words { cut, .. })) = step;
        // (Steps with one cut share it; each other one is a mask of the frame, drawn box by box.)
        if let Some(cut) = cut.as_ref().filter(|cut| before.is_none_or(|before| !Arc::ptr_eq(cut, before))) {
            all += 1.0 + cut.iter().map(|at| far([at[0], at[1]], [at[2], at[3]]) / 5.0 + 0.001).sum::<f64>();
        }
        before = cut.as_ref();
        all += match step {
            Step::Bitmap { at, .. } => area(*at),
            Step::Form { path, line, .. } => {
                let (mut over, mut long, mut last) = ([f64::MAX, f64::MAX, f64::MIN, f64::MIN], [0.0; 2], None);
                for [x, y] in path.iter().flat_map(Go::points).copied() {
                    over = [over[0].min(x), over[1].min(y), over[2].max(x), over[3].max(y)];
                    let from: [f64; 2] = last.replace([x, y]).unwrap_or([x, y]);
                    long[0] += far(from, [x, y]);
                    long[1] += (x - from[0]).abs() + (y - from[1]).abs();
                }
                // (Dashes are made all along the line, beyond the frame too: some 170 for each 1.)
                let dashes = line.as_ref().filter(|line| !line.dashes.is_empty()).map_or(0.0, |line| {
                    let one = (line.width * shape.min(1.0)).max(0.003);
                    let ends = if line.ends == Ends::Flat { 0.0 } else { one.sqrt() * 0.02 };
                    long[1] * (0.006 + ends) / (line.dashes.iter().sum::<f64>() * one).max(1e-9)
                });
                // (A wide line covers more than its places do, and is made round at each of them, and at the
                // ends of its dashes, of many small lines.)
                let wide = line.as_ref().map_or(0.0, |line| line.width);
                let half = [wide / 2.0, wide * shape / 2.0];
                let over = [over[0] - half[0], over[1] - half[1], over[2] + half[0], over[3] + half[1]];
                area(over) + long[0] * 0.1 + dashes + path.len() as f64 * wide.sqrt() * 0.01
            }
            Step::Words(words) => {
                let (High::Letters(high) | High::Line(high)) = words.high;
                words.words.chars().count() as f64 * high.clamp(0.0, 1.0).powi(2)
            }
        };
    }
    all
}

/// A refusal at a record of this kind.
type At = (Option<u32>, Why);
/// What a file draws, and the shape of its frame.
type Read = Result<(Vec<Step>, f64), At>;

fn u16_at(bytes: &[u8], from: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*bytes.get(from..)?.first_chunk()?))
}

fn i16_at(bytes: &[u8], from: usize) -> Option<i16> {
    Some(i16::from_le_bytes(*bytes.get(from..)?.first_chunk()?))
}

fn u32_at(bytes: &[u8], from: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*bytes.get(from..)?.first_chunk()?))
}

fn i32_at(bytes: &[u8], from: usize) -> Option<i32> {
    Some(i32::from_le_bytes(*bytes.get(from..)?.first_chunk()?))
}

/// The raster operation that lays a bitmap over what is there as it is.
const COPY: u32 = 0x00CC_0020;
