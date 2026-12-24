//! H.265 (HEVC), as far as a decoder that must be told everything about each picture needs it
//! read: a Raspberry Pi's (`rpi-hevc-dec` on a Pi 5, `rpivid` on a Pi 4; V4L2's "stateless"
//! kind) decodes the slices' data itself, but takes the parameter sets, each slice's header
//! and which pictures a picture is predicted from as plain values, which whoever drives it
//! reads out of the stream. This module reads them (ITU-T H.265, sections 7.3 and 7.4); what
//! follows from them for each picture (its order, its references, when it is shown) is in
//! [`pictures`], and the values as the kernel takes them in [`controls`].
//!
//! Plain functions over bytes, with no hardware: built and tested on every system. A stream is
//! a file somebody was given, so nothing read from it is trusted: every count is held to what
//! the standard allows before anything is sized or indexed by it, and what the standard allows
//! but the decoder does not take is refused with its reason (the video is then decoded by
//! FFmpeg, as before).

pub(crate) mod controls;
pub(crate) mod pictures;

/// A stream that can't be read, or that the decoder is not given: why.
pub(crate) type Read<T> = Result<T, String>;

/// The kinds of NAL unit this module tells apart (`nal_unit_type`).
pub(crate) mod nal {
    pub(crate) const RADL_N: u8 = 6;
    pub(crate) const RASL_R: u8 = 9;
    pub(crate) const BLA_W_LP: u8 = 16;
    pub(crate) const BLA_N_LP: u8 = 18;
    pub(crate) const IDR_W_RADL: u8 = 19;
    pub(crate) const IDR_N_LP: u8 = 20;
    pub(crate) const CRA: u8 = 21;
    /// The last kind that starts a picture anywhere in a stream (an IRAP picture's).
    pub(crate) const LAST_IRAP: u8 = 23;
    pub(crate) const SPS: u8 = 33;
    pub(crate) const PPS: u8 = 34;
    pub(crate) const END_OF_SEQUENCE: u8 = 36;
    pub(crate) const END_OF_STREAM: u8 = 37;

    /// A slice of a picture.
    pub(crate) fn is_slice(kind: u8) -> bool {
        kind <= RASL_R || (BLA_W_LP..=CRA).contains(&kind)
    }

    /// A picture a stream can be decoded from (IDR, BLA or CRA).
    pub(crate) fn is_irap(kind: u8) -> bool {
        (BLA_W_LP..=LAST_IRAP).contains(&kind)
    }

    pub(crate) fn is_idr(kind: u8) -> bool {
        kind == IDR_W_RADL || kind == IDR_N_LP
    }

    /// A picture shown before the IRAP picture it follows in the stream, predicted from
    /// pictures before that one (RASL): not decodable when decoding starts at its IRAP.
    pub(crate) fn is_rasl(kind: u8) -> bool {
        kind == 8 || kind == RASL_R
    }

    /// A picture shown before its IRAP picture that needs nothing from before it (RADL).
    pub(crate) fn is_radl(kind: u8) -> bool {
        kind == RADL_N || kind == 7
    }

    /// A picture no later picture of its own temporal layer is predicted from (the kinds
    /// whose names end in `_N`).
    pub(crate) fn is_sub_layer_non_reference(kind: u8) -> bool {
        kind <= 14 && kind.is_multiple_of(2)
    }
}

/// What a NAL unit's two-byte header says: its kind, its layer and its temporal layer plus one.
pub(crate) fn nal_header(unit: &[u8]) -> Option<(u8, u8, u8)> {
    let (first, second) = (*unit.first()?, *unit.get(1)?);
    Some(((first >> 1) & 0x3f, ((first & 1) << 5) | (second >> 3), second & 7))
}

/// An access unit's NAL units (Annex B: each after a start code of three or four bytes),
/// without their start codes or the zero bytes that may follow one.
pub(crate) fn nal_units(unit: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = unit;
    std::iter::from_fn(move || {
        loop {
            let from = rest.windows(3).position(|bytes| bytes == [0, 0, 1])? + 3;
            let after = &rest[from..];
            let to = after.windows(3).position(|bytes| bytes == [0, 0, 1]).unwrap_or(after.len());
            rest = &after[to..];
            let mut nal = &after[..to];
            while let [kept @ .., 0] = nal {
                nal = kept;
            }
            if !nal.is_empty() {
                return Some(nal);
            }
        }
    })
}

/// A NAL unit read bit by bit, most significant first, leaving out the bytes put in to keep
/// start codes from appearing inside it (a 3 after two zero bytes).
pub(crate) struct Bits<'a> {
    bytes: &'a [u8],
    /// The byte the next bit is read from.
    at: usize,
    /// How many of its bits are read.
    used: u8,
    /// How many zero bytes came just before it.
    zeros: u8,
    /// How many bits have been read in all.
    read: usize,
}

impl<'a> Bits<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Bits<'a> {
        Bits { bytes, at: 0, used: 0, zeros: 0, read: 0 }
    }

    pub(crate) fn flag(&mut self) -> Read<bool> {
        let byte = *self.bytes.get(self.at).ok_or("it ends part way")?;
        let bit = (byte >> (7 - self.used)) & 1;
        self.used += 1;
        self.read += 1;
        if self.used == 8 {
            self.used = 0;
            self.at += 1;
            self.zeros = if byte == 0 { self.zeros.saturating_add(1) } else { 0 };
            if self.zeros >= 2 && self.bytes.get(self.at) == Some(&3) {
                self.at += 1;
                self.zeros = 0;
            }
        }
        Ok(bit == 1)
    }

    /// `count` bits as a number (`u(n)`), 32 at most.
    pub(crate) fn bits(&mut self, count: u32) -> Read<u32> {
        if count > 32 {
            return Err("a value of more than 32 bits".to_owned());
        }
        let mut value: u64 = 0;
        for _ in 0..count {
            value = (value << 1) | u64::from(self.flag()?);
        }
        Ok(value as u32)
    }

    pub(crate) fn skip(&mut self, count: usize) -> Read<()> {
        for _ in 0..count {
            self.flag()?;
        }
        Ok(())
    }

    /// An unsigned Exp-Golomb value (`ue(v)`).
    pub(crate) fn ue(&mut self) -> Read<u32> {
        let mut zeros = 0;
        while !self.flag()? {
            zeros += 1;
            if zeros > 31 {
                return Err("a value too large".to_owned());
            }
        }
        Ok(((1u64 << zeros) - 1 + u64::from(self.bits(zeros)?)) as u32)
    }

    /// [`Bits::ue`] held to `most`.
    pub(crate) fn ue_to(&mut self, most: u32, what: &str) -> Read<u32> {
        let value = self.ue()?;
        if value > most {
            return Err(format!("{what} is {value}, over {most}"));
        }
        Ok(value)
    }

    /// A signed Exp-Golomb value (`se(v)`).
    pub(crate) fn se(&mut self) -> Read<i32> {
        let value = i64::from(self.ue()?);
        Ok(if value % 2 == 1 { (value + 1) / 2 } else { -(value / 2) } as i32)
    }

    /// [`Bits::se`] held to `least..=most`.
    pub(crate) fn se_in(&mut self, least: i32, most: i32, what: &str) -> Read<i32> {
        let value = self.se()?;
        if value < least || value > most {
            return Err(format!("{what} is {value}, outside {least} to {most}"));
        }
        Ok(value)
    }

    /// How many bits have been read (of the unit without the bytes left out).
    pub(crate) fn read(&self) -> usize {
        self.read
    }

    /// Reads the bits that end a header (a one, then zeros up to a whole byte), and gives the
    /// place of the byte after them in the unit as it was given.
    pub(crate) fn end_of_header(&mut self) -> Read<usize> {
        if !self.flag()? {
            return Err("a header does not end where it should".to_owned());
        }
        while self.used != 0 {
            self.flag()?;
        }
        Ok(self.at)
    }
}

/// `Ceil(Log2(value))`: how many bits tell `value` things apart.
pub(crate) fn bits_for(value: u32) -> u32 {
    match value {
        0 | 1 => 0,
        value => 32 - (value - 1).leading_zeros(),
    }
}

/// A set of pictures before and after a picture that it or later pictures are predicted from
/// (a short-term reference picture set), each as how far its place in the order shown is from
/// the picture's, and whether the picture itself uses it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ShortTerm {
    /// Those shown before, nearest first (differences below zero).
    pub(crate) before: Vec<(i32, bool)>,
    /// Those shown after, nearest first.
    pub(crate) after: Vec<(i32, bool)>,
}

impl ShortTerm {
    fn count(&self) -> usize {
        self.before.len() + self.after.len()
    }

    /// Reads set number `index` of `count` (`st_ref_pic_set`), which may be said as its
    /// difference from one of `sets` before it. Also gives how many pictures the set it was
    /// said from holds (0 for one said by itself).
    fn read(bits: &mut Bits<'_>, index: usize, count: usize, sets: &[ShortTerm]) -> Read<(ShortTerm, u8)> {
        let predicted = index != 0 && bits.flag()?;
        if !predicted {
            let before = bits.ue_to(MOST_HELD as u32, "the pictures before in a reference set")? as usize;
            let after = bits.ue_to((MOST_HELD - before) as u32, "the pictures after in a reference set")? as usize;
            let mut set = ShortTerm::default();
            for (list, sign, many) in [(&mut set.before, -1, before), (&mut set.after, 1, after)] {
                let mut at: i32 = 0;
                for _ in 0..many {
                    at += sign * (bits.ue_to(1 << 15, "a reference's distance")? as i32 + 1);
                    list.push((at, bits.flag()?));
                }
            }
            return Ok((set, 0));
        }
        let back = if index == count { bits.ue_to(index as u32 - 1, "a reference set's source")? as usize } else { 0 };
        let source = sets.get(index - (back + 1)).ok_or("a reference set said from one that is not there")?;
        let negative = bits.flag()?;
        let step = bits.ue_to((1 << 15) - 1, "a reference set's step")? as i32 + 1;
        let step = if negative { -step } else { step };
        // For each picture of the source, then the source's own picture: whether this picture
        // uses it, and whether the set keeps it at all.
        let mut kept = Vec::with_capacity(source.count() + 1);
        for _ in 0..=source.count() {
            let used = bits.flag()?;
            kept.push((used, used || bits.flag()?));
        }
        let (befores, afters) = (source.before.len(), source.after.len());
        let mut set = ShortTerm::default();
        // (H.265 equations 7-61 and 7-62: the source's pictures moved by the step, sorted
        // again by which side of this picture they fall.)
        let moved = |at: i32| at + step;
        for j in (0..afters).rev() {
            let (at, (used, keep)) = (moved(source.after[j].0), kept[befores + j]);
            if at < 0 && keep {
                set.before.push((at, used));
            }
        }
        if step < 0 && kept[source.count()].1 {
            set.before.push((step, kept[source.count()].0));
        }
        for j in 0..befores {
            let (at, (used, keep)) = (moved(source.before[j].0), kept[j]);
            if at < 0 && keep {
                set.before.push((at, used));
            }
        }
        for j in (0..befores).rev() {
            let (at, (used, keep)) = (moved(source.before[j].0), kept[j]);
            if at > 0 && keep {
                set.after.push((at, used));
            }
        }
        if step > 0 && kept[source.count()].1 {
            set.after.push((step, kept[source.count()].0));
        }
        for j in 0..afters {
            let (at, (used, keep)) = (moved(source.after[j].0), kept[befores + j]);
            if at > 0 && keep {
                set.after.push((at, used));
            }
        }
        if set.count() > MOST_HELD {
            return Err("a reference set of more pictures than a decoder holds".to_owned());
        }
        Ok((set, source.count() as u8))
    }
}

/// The most pictures a decoder holds for a stream (H.265's limit on `sps_max_dec_pic_buffering`).
pub(crate) const MOST_HELD: usize = 16;

/// The lists a stream scales its coefficients by, as the kernel takes them: each list in the
/// order of its block's rows (`v4l2_ctrl_hevc_scaling_matrix`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScalingLists {
    pub(crate) by_4: [[u8; 16]; 6],
    pub(crate) by_8: [[u8; 64]; 6],
    pub(crate) by_16: [[u8; 64]; 6],
    pub(crate) by_32: [[u8; 64]; 2],
    pub(crate) dc_16: [u8; 6],
    pub(crate) dc_32: [u8; 2],
}

/// The lists used where a stream says none of its own (H.265 table 7-6), in the order their
/// values are said (along the block's diagonals): for blocks predicted within a picture, and
/// for those predicted from another.
const DEFAULT_INTRA: [u8; 64] = [
    16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 17, 16, 17, 16, 17, 18, 17, 18, 18, 17, 18, 21, 19, 20, 21, 20, 19, 21, 24,
    22, 22, 24, 24, 22, 22, 24, 25, 25, 27, 30, 27, 25, 25, 29, 31, 35, 35, 31, 29, 36, 41, 44, 41, 36, 47, 54, 54, 47,
    65, 70, 65, 88, 88, 115,
];
const DEFAULT_INTER: [u8; 64] = [
    16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 17, 17, 17, 17, 17, 18, 18, 18, 18, 18, 18, 20, 20, 20, 20, 20, 20, 20, 24,
    24, 24, 24, 24, 24, 24, 24, 25, 25, 25, 25, 25, 25, 25, 28, 28, 28, 28, 28, 28, 33, 33, 33, 33, 33, 41, 41, 41, 41,
    54, 54, 54, 71, 71, 91,
];

/// Where in a block of `side` by `side` (rows first) the values of a list are, in the order
/// they are said: along the diagonals, each from its lower left end up (H.265 section 6.5.3).
fn diagonal<const N: usize>(side: usize) -> [usize; N] {
    let mut order = [0; N];
    let (mut at, mut x, mut y) = (0, 0i32, 0i32);
    while at < N {
        while y >= 0 {
            if (x as usize) < side && (y as usize) < side {
                order[at] = y as usize * side + x as usize;
                at += 1;
            }
            y -= 1;
            x += 1;
        }
        y = x;
        x = 0;
    }
    order
}

impl ScalingLists {
    /// The lists of a stream that scales by lists and says none.
    pub(crate) fn defaults() -> ScalingLists {
        let order = diagonal::<64>(8);
        let (mut intra, mut inter) = ([0; 64], [0; 64]);
        for (said, at) in order.into_iter().enumerate() {
            intra[at] = DEFAULT_INTRA[said];
            inter[at] = DEFAULT_INTER[said];
        }
        let six = [intra, intra, intra, inter, inter, inter];
        ScalingLists {
            by_4: [[16; 16]; 6],
            by_8: six,
            by_16: six,
            by_32: [intra, inter],
            dc_16: [16; 6],
            dc_32: [16; 2],
        }
    }

    /// Reads a stream's lists (`scaling_list_data`).
    fn read(bits: &mut Bits<'_>) -> Read<ScalingLists> {
        let mut lists = ScalingLists::defaults();
        let defaults = ScalingLists::defaults();
        let (order_4, order_8) = (diagonal::<16>(4), diagonal::<64>(8));
        for size in 0..4usize {
            // (The largest blocks have two lists, numbered 0 and 3 in the stream, and a list
            // said from another says how many lists back in those numbers' thirds.)
            for matrix in 0..if size == 3 { 2 } else { 6 } {
                let said = bits.flag()?;
                if !said {
                    let back = bits.ue_to(matrix as u32, "a scaling list's source")? as usize;
                    let (from, own) = (matrix - back, back == 0);
                    match size {
                        0 => lists.by_4[matrix] = if own { defaults.by_4[matrix] } else { lists.by_4[from] },
                        1 => lists.by_8[matrix] = if own { defaults.by_8[matrix] } else { lists.by_8[from] },
                        2 => {
                            lists.by_16[matrix] = if own { defaults.by_16[matrix] } else { lists.by_16[from] };
                            lists.dc_16[matrix] = if own { 16 } else { lists.dc_16[from] };
                        }
                        _ => {
                            lists.by_32[matrix] = if own { defaults.by_32[matrix] } else { lists.by_32[from] };
                            lists.dc_32[matrix] = if own { 16 } else { lists.dc_32[from] };
                        }
                    }
                    continue;
                }
                let mut next: i32 = 8;
                if size > 1 {
                    next = bits.se_in(-7, 247, "a scaling list's first value")? + 8;
                    match size {
                        2 => lists.dc_16[matrix] = next as u8,
                        _ => lists.dc_32[matrix] = next as u8,
                    }
                }
                let values = if size == 0 { 16 } else { 64 };
                for at in 0..values {
                    next = (next + bits.se_in(-128, 127, "a scaling list's step")? + 256) % 256;
                    match size {
                        0 => lists.by_4[matrix][order_4[at]] = next as u8,
                        1 => lists.by_8[matrix][order_8[at]] = next as u8,
                        2 => lists.by_16[matrix][order_8[at]] = next as u8,
                        _ => lists.by_32[matrix][order_8[at]] = next as u8,
                    }
                }
            }
        }
        Ok(lists)
    }
}

/// A sequence parameter set: what holds for every picture of a stretch of the stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Sequence {
    pub(crate) video_set: u8,
    pub(crate) id: u8,
    /// The stream's temporal layers, less one.
    pub(crate) top_layer: u8,
    /// How wide and tall each picture is decoded.
    pub(crate) coded: (u32, u32),
    /// The part of it that is shown, from the top left.
    pub(crate) shown: (u32, u32),
    /// Whether the part shown starts at the picture's top left corner.
    pub(crate) cropped_from_corner: bool,
    /// Bits a sample, less 8.
    pub(crate) depth: u8,
    /// How many bits of a picture's place in the order shown each slice says.
    pub(crate) order_bits: u8,
    /// For the stream's top temporal layer: how many pictures the decoder holds less one, how
    /// many may be decoded before one shown earlier, and the latency figure plus one.
    pub(crate) holds: u8,
    pub(crate) reorders: u8,
    pub(crate) latency: u32,
    pub(crate) min_coding_block: u8,
    pub(crate) coding_block_span: u8,
    pub(crate) min_transform_block: u8,
    pub(crate) transform_block_span: u8,
    pub(crate) transform_depth_inter: u8,
    pub(crate) transform_depth_intra: u8,
    /// The stream scales by lists: these, its own or the standard's.
    pub(crate) scaling: Option<Box<ScalingLists>>,
    pub(crate) asymmetric_partitions: bool,
    pub(crate) sample_adaptive_offset: bool,
    pub(crate) pcm: Option<Pcm>,
    pub(crate) short_terms: Vec<ShortTerm>,
    /// Whether slices may name long-term references, and those the set itself names: the low
    /// bits of each one's place in the order shown, and whether a picture naming it uses it.
    pub(crate) long_terms_allowed: bool,
    pub(crate) long_terms: Vec<(u32, bool)>,
    pub(crate) temporal_motion: bool,
    pub(crate) strong_intra_smoothing: bool,
}

/// A sequence's raw (PCM) blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Pcm {
    pub(crate) luma_depth: u8,
    pub(crate) chroma_depth: u8,
    pub(crate) min_block: u8,
    pub(crate) block_span: u8,
    pub(crate) loop_filter_disabled: bool,
}

impl Sequence {
    /// The side of the largest coding block, as a power of two.
    pub(crate) fn tree_block_bits(&self) -> u32 {
        u32::from(self.min_coding_block) + 3 + u32::from(self.coding_block_span)
    }

    /// How many of those blocks a picture is wide and tall.
    pub(crate) fn tree_blocks(&self) -> (u32, u32) {
        let side = 1u32 << self.tree_block_bits();
        (self.coded.0.div_ceil(side), self.coded.1.div_ceil(side))
    }

    /// Reads a sequence parameter set (a whole NAL unit, its header included).
    pub(crate) fn read(unit: &[u8]) -> Read<Sequence> {
        let mut bits = Bits::new(unit);
        bits.skip(16)?;
        let video_set = bits.bits(4)? as u8;
        let top_layer = bits.bits(3)? as u8;
        if top_layer > 6 {
            return Err("more temporal layers than the standard has".to_owned());
        }
        bits.skip(1)?;
        // The profile, tier and level: of the profile only whether it is Main or Main 10 (or
        // says a decoder for those can decode it). The others have parts this does not read.
        bits.skip(3)?;
        let profile = bits.bits(5)?;
        let fits = bits.bits(32)?;
        // (Some streams of Main name no profile at all, 0: what they hold is checked below,
        // by the sampling, the depths and the extensions.)
        let main = profile <= 2 || fits & (0b11 << 29) != 0;
        if !main {
            return Err(format!("it is of H.265 profile {profile}, not Main or Main 10"));
        }
        bits.skip(4 + 44 + 8)?;
        let mut layers = Vec::with_capacity(usize::from(top_layer));
        for _ in 0..top_layer {
            layers.push((bits.flag()?, bits.flag()?));
        }
        if top_layer > 0 {
            bits.skip(2 * (8 - usize::from(top_layer)))?;
        }
        for (profile, level) in layers {
            bits.skip(if profile { 88 } else { 0 } + if level { 8 } else { 0 })?;
        }
        let id = bits.ue_to(15, "the sequence parameter set's number")? as u8;
        let chroma = bits.ue_to(3, "the colour sampling")?;
        if chroma != 1 {
            return Err("its colour is not sampled 4:2:0".to_owned());
        }
        let coded = (bits.ue_to(8192, "the width")?, bits.ue_to(8192, "the height")?);
        if coded.0 < 16 || coded.1 < 16 {
            return Err(format!("its pictures are {} x {}", coded.0, coded.1));
        }
        let mut crop = [0u32; 4];
        if bits.flag()? {
            for side in &mut crop {
                *side = bits.ue_to(4096, "the part shown")? * 2;
            }
        }
        if crop[0] + crop[1] >= coded.0 || crop[2] + crop[3] >= coded.1 {
            return Err("the part of its pictures that is shown is empty".to_owned());
        }
        let shown = (coded.0 - crop[0] - crop[1], coded.1 - crop[2] - crop[3]);
        let depth = bits.ue_to(8, "the bit depth")? as u8;
        if bits.ue_to(8, "the colour bit depth")? as u8 != depth {
            return Err("its colour has another bit depth than its brightness".to_owned());
        }
        if depth != 0 && depth != 2 {
            return Err(format!("it has {} bits a sample", depth + 8));
        }
        let order_bits = bits.ue_to(12, "the picture order's bits")? as u8 + 4;
        let every_layer = bits.flag()?;
        let (mut holds, mut reorders, mut latency) = (0, 0, 0);
        for _ in if every_layer { 0 } else { top_layer }..=top_layer {
            holds = bits.ue_to(MOST_HELD as u32 - 1, "the pictures a decoder holds")? as u8;
            reorders = bits.ue_to(u32::from(holds), "the pictures decoded ahead")? as u8;
            latency = bits.ue_to(u32::MAX - 1, "the latency")?;
        }
        let min_coding_block = bits.ue_to(3, "the smallest coding block")? as u8;
        let coding_block_span = bits.ue_to(3, "the largest coding block")? as u8;
        let min_transform_block = bits.ue_to(3, "the smallest transform block")? as u8;
        let transform_block_span = bits.ue_to(3, "the largest transform block")? as u8;
        let tree = u32::from(min_coding_block) + 3 + u32::from(coding_block_span);
        let transform = u32::from(min_transform_block) + 2 + u32::from(transform_block_span);
        if !(4..=6).contains(&tree) || transform > 5 || transform > tree || min_transform_block > min_coding_block {
            return Err("its block sizes are not ones the standard allows".to_owned());
        }
        // (The decoder's driver takes the sizes as they are said: a picture is whole coding
        // blocks.)
        if (coded.0 | coded.1) & ((1 << (u32::from(min_coding_block) + 3)) - 1) != 0 {
            return Err("its pictures are not whole coding blocks".to_owned());
        }
        let most_depth = tree - (u32::from(min_transform_block) + 2);
        let transform_depth_inter = bits.ue_to(most_depth, "the transform depth")? as u8;
        let transform_depth_intra = bits.ue_to(most_depth, "the transform depth")? as u8;
        let scaling = match bits.flag()? {
            false => None,
            true if bits.flag()? => Some(Box::new(ScalingLists::read(&mut bits)?)),
            true => Some(Box::new(ScalingLists::defaults())),
        };
        let asymmetric_partitions = bits.flag()?;
        let sample_adaptive_offset = bits.flag()?;
        let pcm = if bits.flag()? {
            let (luma_depth, chroma_depth) = (bits.bits(4)? as u8, bits.bits(4)? as u8);
            let min_block = bits.ue_to(2, "the smallest raw block")? as u8;
            let block_span = bits.ue_to(2, "the largest raw block")? as u8;
            // (Not refused: raw blocks said to be smaller than the smallest coding block, which
            // streams made to test decoders say, and which then never come.)
            let largest = u32::from(min_block) + 3 + u32::from(block_span);
            let bits_a_sample = depth + 8;
            if luma_depth + 1 > bits_a_sample || chroma_depth + 1 > bits_a_sample || largest > tree.min(5) {
                return Err("its raw blocks are not ones the standard allows".to_owned());
            }
            Some(Pcm { luma_depth, chroma_depth, min_block, block_span, loop_filter_disabled: bits.flag()? })
        } else {
            None
        };
        let count = bits.ue_to(64, "the reference sets")? as usize;
        let mut short_terms: Vec<ShortTerm> = Vec::with_capacity(count);
        for index in 0..count {
            let (set, _) = ShortTerm::read(&mut bits, index, count, &short_terms)?;
            short_terms.push(set);
        }
        let long_terms_allowed = bits.flag()?;
        let mut long_terms = Vec::new();
        if long_terms_allowed {
            for _ in 0..bits.ue_to(32, "the long-term references")? {
                long_terms.push((bits.bits(u32::from(order_bits))?, bits.flag()?));
            }
        }
        let temporal_motion = bits.flag()?;
        let strong_intra_smoothing = bits.flag()?;
        // (What follows says how the pictures are meant to be shown and timed, and parts of
        // other profiles: nothing a Main or Main 10 picture is decoded by.)
        Ok(Sequence {
            video_set,
            id,
            top_layer,
            coded,
            shown,
            cropped_from_corner: crop[0] == 0 && crop[2] == 0,
            depth,
            order_bits,
            holds,
            reorders,
            latency,
            min_coding_block,
            coding_block_span,
            min_transform_block,
            transform_block_span,
            transform_depth_inter,
            transform_depth_intra,
            scaling,
            asymmetric_partitions,
            sample_adaptive_offset,
            pcm,
            short_terms,
            long_terms_allowed,
            long_terms,
            temporal_motion,
            strong_intra_smoothing,
        })
    }
}

/// The most tile columns and rows the kernel is told of (`v4l2_ctrl_hevc_pps`), which are
/// also the most the standard's highest level allows.
pub(crate) const MOST_TILE_COLUMNS: usize = 20;
pub(crate) const MOST_TILE_ROWS: usize = 22;

/// A picture parameter set: what holds for the pictures that name it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PictureSet {
    pub(crate) id: u8,
    pub(crate) sequence: u8,
    pub(crate) dependent_slices: bool,
    pub(crate) output_flag: bool,
    pub(crate) extra_slice_bits: u8,
    pub(crate) sign_hiding: bool,
    pub(crate) cabac_init: bool,
    /// How many references each list has where a slice doesn't say, less one.
    pub(crate) references: [u8; 2],
    pub(crate) qp: i8,
    pub(crate) constrained_intra: bool,
    pub(crate) transform_skip: bool,
    /// How deep a block's quantiser may change, where it may.
    pub(crate) qp_delta_depth: Option<u8>,
    pub(crate) chroma_qp: [i8; 2],
    pub(crate) slice_chroma_qp: bool,
    pub(crate) weighted: bool,
    pub(crate) weighted_both: bool,
    pub(crate) bypass: bool,
    pub(crate) tiles: Option<Tiles>,
    pub(crate) wavefront: bool,
    pub(crate) filter_across_slices: bool,
    pub(crate) deblocking_control: bool,
    pub(crate) deblocking_override: bool,
    pub(crate) deblocking_disabled: bool,
    pub(crate) beta: i8,
    pub(crate) tc: i8,
    pub(crate) scaling: Option<Box<ScalingLists>>,
    pub(crate) lists_modification: bool,
    pub(crate) merge_level: u8,
    pub(crate) slice_extension: bool,
}

/// A picture cut into tiles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Tiles {
    pub(crate) columns: u8,
    pub(crate) rows: u8,
    /// The widths of all columns but the last and the heights of all rows but the last, in
    /// coding tree blocks less one, where they are not all alike.
    pub(crate) sizes: Option<(Vec<u8>, Vec<u8>)>,
    pub(crate) filter_across: bool,
}

impl PictureSet {
    /// Reads a picture parameter set (a whole NAL unit).
    pub(crate) fn read(unit: &[u8]) -> Read<PictureSet> {
        let mut bits = Bits::new(unit);
        bits.skip(16)?;
        let id = bits.ue_to(63, "the picture parameter set's number")? as u8;
        let sequence = bits.ue_to(15, "the sequence parameter set's number")? as u8;
        let dependent_slices = bits.flag()?;
        let output_flag = bits.flag()?;
        let extra_slice_bits = bits.bits(3)? as u8;
        let sign_hiding = bits.flag()?;
        let cabac_init = bits.flag()?;
        let references = [bits.ue_to(14, "the references")? as u8, bits.ue_to(14, "the references")? as u8];
        let qp = bits.se_in(-(26 + 12), 25, "the quantiser")? as i8;
        let constrained_intra = bits.flag()?;
        let transform_skip = bits.flag()?;
        let qp_delta_depth = if bits.flag()? { Some(bits.ue_to(3, "the quantiser depth")? as u8) } else { None };
        let chroma_qp =
            [bits.se_in(-12, 12, "a colour quantiser")? as i8, bits.se_in(-12, 12, "a colour quantiser")? as i8];
        let slice_chroma_qp = bits.flag()?;
        let weighted = bits.flag()?;
        let weighted_both = bits.flag()?;
        let bypass = bits.flag()?;
        let tiled = bits.flag()?;
        let wavefront = bits.flag()?;
        let tiles = if tiled {
            let columns = bits.ue_to(MOST_TILE_COLUMNS as u32 - 1, "the tile columns")? as u8 + 1;
            let rows = bits.ue_to(MOST_TILE_ROWS as u32 - 1, "the tile rows")? as u8 + 1;
            let sizes = if bits.flag()? {
                None
            } else {
                let mut widths = Vec::new();
                for _ in 1..columns {
                    widths.push(bits.ue_to(255, "a tile's width")? as u8);
                }
                let mut heights = Vec::new();
                for _ in 1..rows {
                    heights.push(bits.ue_to(255, "a tile's height")? as u8);
                }
                Some((widths, heights))
            };
            Some(Tiles { columns, rows, sizes, filter_across: bits.flag()? })
        } else {
            None
        };
        let filter_across_slices = bits.flag()?;
        let deblocking_control = bits.flag()?;
        let (mut deblocking_override, mut deblocking_disabled, mut beta, mut tc) = (false, false, 0, 0);
        if deblocking_control {
            deblocking_override = bits.flag()?;
            deblocking_disabled = bits.flag()?;
            if !deblocking_disabled {
                beta = bits.se_in(-6, 6, "the deblocking filter's strength")? as i8;
                tc = bits.se_in(-6, 6, "the deblocking filter's strength")? as i8;
            }
        }
        let scaling = if bits.flag()? { Some(Box::new(ScalingLists::read(&mut bits)?)) } else { None };
        let lists_modification = bits.flag()?;
        let merge_level = bits.ue_to(4, "the merge level")? as u8;
        let slice_extension = bits.flag()?;
        // (Extensions follow, which a decoder of Main and Main 10 passes over, as the standard
        // has it: a stream of those profiles may set their flags and means nothing by them,
        // and the profiles they belong to are refused by their sequence parameter set.)
        Ok(PictureSet {
            id,
            sequence,
            dependent_slices,
            output_flag,
            extra_slice_bits,
            sign_hiding,
            cabac_init,
            references,
            qp,
            constrained_intra,
            transform_skip,
            qp_delta_depth,
            chroma_qp,
            slice_chroma_qp,
            weighted,
            weighted_both,
            bypass,
            tiles,
            wavefront,
            filter_across_slices,
            deblocking_control,
            deblocking_override,
            deblocking_disabled,
            beta,
            tc,
            scaling,
            lists_modification,
            merge_level,
            slice_extension,
        })
    }
}

/// The most references a list has (`num_ref_idx_active_minus1` is 14 at most).
pub(crate) const MOST_REFERENCES: usize = 15;

/// How one list's references are weighted, as the kernel takes it (`v4l2_hevc_pred_weight_table`,
/// one list's half): for each, the weight's difference from one and the offset, for brightness
/// and for each colour value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ListWeights {
    pub(crate) luma_weight: [i8; 16],
    pub(crate) luma_offset: [i8; 16],
    pub(crate) chroma_weight: [[i8; 2]; 16],
    pub(crate) chroma_offset: [[i8; 2]; 16],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Weights {
    pub(crate) luma_denominator: u8,
    pub(crate) chroma_denominator_delta: i8,
    pub(crate) lists: [ListWeights; 2],
}

impl Weights {
    /// Reads a slice's weights (`pred_weight_table`) for lists of `counts` references.
    fn read(bits: &mut Bits<'_>, counts: [usize; 2]) -> Read<Weights> {
        let luma_denominator = bits.ue_to(7, "the weights' scale")? as u8;
        let delta = bits.se_in(-7, 7, "the colour weights' scale")?;
        let chroma_denominator = i32::from(luma_denominator) + delta;
        if !(0..=7).contains(&chroma_denominator) {
            return Err("the colour weights' scale is outside 0 to 7".to_owned());
        }
        let mut weights = Weights { luma_denominator, chroma_denominator_delta: delta as i8, ..Weights::default() };
        for (list, count) in weights.lists.iter_mut().zip(counts) {
            let mut luma = [false; 16];
            let mut chroma = [false; 16];
            for said in luma.iter_mut().take(count) {
                *said = bits.flag()?;
            }
            for said in chroma.iter_mut().take(count) {
                *said = bits.flag()?;
            }
            for at in 0..count {
                if luma[at] {
                    list.luma_weight[at] = bits.se_in(-128, 127, "a weight")? as i8;
                    list.luma_offset[at] = bits.se_in(-128, 127, "a weight's offset")? as i8;
                }
                if chroma[at] {
                    for value in 0..2 {
                        let weight = bits.se_in(-128, 127, "a weight")?;
                        let offset = bits.se_in(-512, 511, "a weight's offset")?;
                        list.chroma_weight[at][value] = weight as i8;
                        // (H.265 equation 7-56: the offset as the decoder uses it.)
                        let whole = (1 << chroma_denominator) + weight;
                        let used = 128 + offset - ((128 * whole) >> chroma_denominator);
                        list.chroma_offset[at][value] = used.clamp(-128, 127) as i8;
                    }
                }
            }
        }
        Ok(weights)
    }
}

/// A long-term reference a slice names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LongTerm {
    /// The low bits of its place in the order shown.
    pub(crate) low: u32,
    pub(crate) used: bool,
    /// How many whole turns of those bits before the picture's own it is, where the slice says.
    pub(crate) turns: Option<u32>,
}

pub(crate) const SLICE_B: u8 = 0;
pub(crate) const SLICE_P: u8 = 1;

pub(crate) const SLICE_I: u8 = 2;

/// A slice segment's header. One that depends on the slice before it has that slice's values
/// in everything it does not say itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Slice {
    /// The picture's first.
    pub(crate) first: bool,
    pub(crate) no_output_of_prior: bool,
    pub(crate) picture_set: u8,
    pub(crate) dependent: bool,
    /// Which coding tree block it starts at.
    pub(crate) address: u32,
    pub(crate) kind: u8,
    pub(crate) output: bool,
    pub(crate) order_low: u32,
    pub(crate) short_term: ShortTerm,
    /// How many bits said the short-term set in the header (none when it names one of the
    /// sequence's), and how many pictures the set it was said from holds.
    pub(crate) short_term_bits: u16,
    pub(crate) short_term_source: u8,
    pub(crate) long_terms: Vec<LongTerm>,
    pub(crate) long_term_bits: u16,
    pub(crate) temporal_motion: bool,
    pub(crate) sao: [bool; 2],
    /// How many references each list has (none for a list the slice does not use).
    pub(crate) references: [u8; 2],
    /// Each list's own order, where the slice says one: places in the picture's references.
    pub(crate) orders: [Option<Vec<u8>>; 2],
    pub(crate) mvd_l1_zero: bool,
    pub(crate) cabac_init: bool,
    pub(crate) collocated_from_first: bool,
    pub(crate) collocated: u8,
    pub(crate) weights: Option<Weights>,
    pub(crate) five_minus_merge_candidates: u8,
    pub(crate) qp_delta: i8,
    pub(crate) chroma_qp: [i8; 2],
    pub(crate) deblocking_disabled: bool,
    pub(crate) beta: i8,
    pub(crate) tc: i8,
    pub(crate) filter_across_slices: bool,
    pub(crate) entry_points: u32,
    /// Where the slice's data starts in its NAL unit, in bytes.
    pub(crate) data_at: usize,
}

impl Slice {
    /// How many of the picture's references the slice's picture uses (`NumPicTotalCurr`).
    pub(crate) fn used_references(&self) -> usize {
        let used = |list: &[(i32, bool)]| list.iter().filter(|(_, used)| *used).count();
        used(&self.short_term.before)
            + used(&self.short_term.after)
            + self.long_terms.iter().filter(|long| long.used).count()
    }

    /// Only what a first look needs: whether the slice is its picture's first, and which
    /// picture parameter set it names.
    pub(crate) fn peek(unit: &[u8]) -> Read<(bool, u8)> {
        let kind = nal_header(unit).ok_or("a slice of no bytes")?.0;
        let mut bits = Bits::new(unit);
        bits.skip(16)?;
        let first = bits.flag()?;
        if nal::is_irap(kind) {
            bits.skip(1)?;
        }
        Ok((first, bits.ue_to(63, "the picture parameter set's number")? as u8))
    }

    /// Reads a slice segment's header (from a whole NAL unit) of a picture of `sequence` and
    /// `set`; `before` is the slice before it in its picture.
    pub(crate) fn read(unit: &[u8], sequence: &Sequence, set: &PictureSet, before: Option<&Slice>) -> Read<Slice> {
        let kind = nal_header(unit).ok_or("a slice of no bytes")?.0;
        let mut bits = Bits::new(unit);
        bits.skip(16)?;
        let first = bits.flag()?;
        let no_output_of_prior = nal::is_irap(kind) && bits.flag()?;
        let picture_set = bits.ue_to(63, "the picture parameter set's number")? as u8;
        let (mut dependent, mut address) = (false, 0);
        if !first {
            dependent = set.dependent_slices && bits.flag()?;
            let (across, down) = sequence.tree_blocks();
            address = bits.bits(bits_for(across * down))?;
            if address >= across * down {
                return Err("a slice starts outside its picture".to_owned());
            }
        }
        let mut slice = if dependent {
            let before = before.ok_or("a slice depends on one that is not there")?;
            Slice { first, no_output_of_prior, picture_set, dependent, address, ..before.clone() }
        } else {
            Self::read_whole(&mut bits, kind, sequence, set)?
        };
        (slice.first, slice.no_output_of_prior, slice.picture_set) = (first, no_output_of_prior, picture_set);
        (slice.dependent, slice.address) = (dependent, address);
        slice.entry_points = 0;
        if set.tiles.is_some() || set.wavefront {
            let (across, down) = sequence.tree_blocks();
            slice.entry_points = bits.ue_to(across * down, "the entry points")?;
            if slice.entry_points > 0 {
                let each = bits.ue_to(31, "an entry point's bits")? + 1;
                bits.skip(each as usize * slice.entry_points as usize)?;
            }
        }
        if set.slice_extension {
            let bytes = bits.ue_to(256, "the slice header's extension")?;
            bits.skip(bytes as usize * 8)?;
        }
        slice.data_at = bits.end_of_header()?;
        if slice.data_at >= unit.len() {
            return Err("a slice with no data".to_owned());
        }
        Ok(slice)
    }

    /// The part of a header that a dependent slice segment leaves out.
    fn read_whole(bits: &mut Bits<'_>, nal_kind: u8, sequence: &Sequence, set: &PictureSet) -> Read<Slice> {
        bits.skip(usize::from(set.extra_slice_bits))?;
        let kind = bits.ue_to(2, "the slice's kind")? as u8;
        let output = !set.output_flag || bits.flag()?;
        let mut slice = Slice {
            first: false,
            no_output_of_prior: false,
            picture_set: set.id,
            dependent: false,
            address: 0,
            kind,
            output,
            order_low: 0,
            short_term: ShortTerm::default(),
            short_term_bits: 0,
            short_term_source: 0,
            long_terms: Vec::new(),
            long_term_bits: 0,
            temporal_motion: false,
            sao: [false; 2],
            references: [0; 2],
            orders: [None, None],
            mvd_l1_zero: false,
            cabac_init: false,
            collocated_from_first: true,
            collocated: 0,
            weights: None,
            five_minus_merge_candidates: 0,
            qp_delta: 0,
            chroma_qp: [0; 2],
            deblocking_disabled: set.deblocking_disabled,
            beta: set.beta,
            tc: set.tc,
            filter_across_slices: set.filter_across_slices,
            entry_points: 0,
            data_at: 0,
        };
        if !nal::is_idr(nal_kind) {
            slice.order_low = bits.bits(u32::from(sequence.order_bits))?;
            let sets = sequence.short_terms.len();
            if !bits.flag()? {
                let from = bits.read();
                let (set, source) = ShortTerm::read(bits, sets, sets, &sequence.short_terms)?;
                (slice.short_term, slice.short_term_source) = (set, source);
                slice.short_term_bits = (bits.read() - from).min(usize::from(u16::MAX)) as u16;
            } else {
                let index = bits.bits(bits_for(sets as u32))? as usize;
                slice.short_term =
                    sequence.short_terms.get(index).ok_or("a slice names a reference set that is not there")?.clone();
            }
            if sequence.long_terms_allowed {
                let from = bits.read();
                let known = sequence.long_terms.len() as u32;
                let named = if known > 0 { bits.ue_to(known, "the long-term references")? } else { 0 };
                let own = bits.ue_to(MOST_HELD as u32, "the long-term references")?;
                if (named + own) as usize > MOST_HELD {
                    return Err("more long-term references than a decoder holds".to_owned());
                }
                let mut turns_before = 0u32;
                for at in 0..named + own {
                    let (low, used) = if at < named {
                        let index = if known > 1 { bits.bits(bits_for(known))? as usize } else { 0 };
                        *sequence.long_terms.get(index).ok_or("a long-term reference that is not there")?
                    } else {
                        (bits.bits(u32::from(sequence.order_bits))?, bits.flag()?)
                    };
                    // (Each is said as its difference from the one before of its kind.)
                    let present = bits.flag()?;
                    let said = if present { bits.ue_to(1 << 16, "a long-term reference's distance")? } else { 0 };
                    turns_before = said + if at == 0 || at == named { 0 } else { turns_before };
                    let turns = present.then_some(turns_before);
                    slice.long_terms.push(LongTerm { low, used, turns });
                }
                slice.long_term_bits = (bits.read() - from).min(usize::from(u16::MAX)) as u16;
            }
            slice.temporal_motion = sequence.temporal_motion && bits.flag()?;
        }
        if sequence.sample_adaptive_offset {
            slice.sao = [bits.flag()?, bits.flag()?];
        }
        if kind == SLICE_P || kind == SLICE_B {
            let both = kind == SLICE_B;
            slice.references = [set.references[0] + 1, if both { set.references[1] + 1 } else { 0 }];
            if bits.flag()? {
                slice.references[0] = bits.ue_to(MOST_REFERENCES as u32 - 1, "the references")? as u8 + 1;
                if both {
                    slice.references[1] = bits.ue_to(MOST_REFERENCES as u32 - 1, "the references")? as u8 + 1;
                }
            }
            let used = slice.used_references();
            if set.lists_modification && used > 1 {
                for list in 0..if both { 2 } else { 1 } {
                    if bits.flag()? {
                        let mut order = Vec::with_capacity(usize::from(slice.references[list]));
                        for _ in 0..slice.references[list] {
                            let entry = bits.bits(bits_for(used as u32))?;
                            if entry as usize >= used {
                                return Err("a slice orders a reference that is not there".to_owned());
                            }
                            order.push(entry as u8);
                        }
                        slice.orders[list] = Some(order);
                    }
                }
            }
            slice.mvd_l1_zero = both && bits.flag()?;
            slice.cabac_init = set.cabac_init && bits.flag()?;
            if slice.temporal_motion {
                slice.collocated_from_first = !both || bits.flag()?;
                let list = usize::from(!slice.collocated_from_first);
                if slice.references[list] > 1 {
                    slice.collocated =
                        bits.ue_to(u32::from(slice.references[list]) - 1, "the collocated picture")? as u8;
                }
            }
            if (set.weighted && kind == SLICE_P) || (set.weighted_both && both) {
                let counts = [usize::from(slice.references[0]), usize::from(slice.references[1])];
                slice.weights = Some(Weights::read(bits, counts)?);
            }
            slice.five_minus_merge_candidates = bits.ue_to(4, "the merge candidates")? as u8;
        }
        slice.qp_delta = bits.se_in(-128, 127, "the slice's quantiser")? as i8;
        if set.slice_chroma_qp {
            slice.chroma_qp =
                [bits.se_in(-12, 12, "a colour quantiser")? as i8, bits.se_in(-12, 12, "a colour quantiser")? as i8];
        }
        if set.deblocking_override && bits.flag()? {
            slice.deblocking_disabled = bits.flag()?;
            if !slice.deblocking_disabled {
                slice.beta = bits.se_in(-6, 6, "the deblocking filter's strength")? as i8;
                slice.tc = bits.se_in(-6, 6, "the deblocking filter's strength")? as i8;
            }
        }
        if set.filter_across_slices && (slice.sao[0] || slice.sao[1] || !slice.deblocking_disabled) {
            slice.filter_across_slices = bits.flag()?;
        }
        Ok(slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes bits, most significant first, and Exp-Golomb values; then the bytes as a NAL
    /// unit, with a 3 put in after two zero bytes wherever the standard has one.
    #[derive(Default)]
    pub(crate) struct Writer {
        bits: Vec<bool>,
    }

    impl Writer {
        pub(crate) fn nal(kind: u8, layer_plus_one: u8) -> Writer {
            let mut writer = Writer::default();
            writer.put(0, 1).put(u32::from(kind), 6).put(0, 6).put(u32::from(layer_plus_one), 3);
            writer
        }
        pub(crate) fn put(&mut self, value: u32, count: u32) -> &mut Writer {
            for bit in (0..count).rev() {
                self.bits.push((value >> bit) & 1 == 1);
            }
            self
        }
        pub(crate) fn flag(&mut self, flag: bool) -> &mut Writer {
            self.put(u32::from(flag), 1)
        }
        pub(crate) fn ue(&mut self, value: u32) -> &mut Writer {
            let code = u64::from(value) + 1;
            let length = 64 - code.leading_zeros();
            self.put(0, length - 1);
            for bit in (0..length).rev() {
                self.bits.push((code >> bit) & 1 == 1);
            }
            self
        }
        pub(crate) fn se(&mut self, value: i32) -> &mut Writer {
            self.ue(if value > 0 { value as u32 * 2 - 1 } else { value.unsigned_abs() * 2 })
        }
        /// Ends the unit: a one, zeros to a whole byte, then `data` as it is.
        pub(crate) fn end(&mut self, data: &[u8]) -> Vec<u8> {
            self.flag(true);
            while !self.bits.len().is_multiple_of(8) {
                self.bits.push(false);
            }
            let plain: Vec<u8> =
                self.bits.chunks(8).map(|byte| byte.iter().fold(0, |byte, bit| (byte << 1) | u8::from(*bit))).collect();
            let mut unit = Vec::new();
            let mut zeros = 0;
            for byte in plain {
                if zeros >= 2 && byte <= 3 {
                    unit.push(3);
                    zeros = 0;
                }
                zeros = if byte == 0 { zeros + 1 } else { 0 };
                unit.push(byte);
            }
            unit.extend_from_slice(data);
            unit
        }
    }

    /// A sequence parameter set of 1920 x 1080 pictures (decoded 1088 tall), 8 bits, two
    /// pictures decoded ahead, with `sets` reference sets written by `write`.
    pub(crate) fn sequence_unit(write: impl FnOnce(&mut Writer)) -> Vec<u8> {
        let mut unit = Writer::nal(nal::SPS, 1);
        unit.put(0, 4).put(0, 3).flag(true);
        // Profile, tier, level: Main, level 4.
        unit.put(0, 3).put(1, 5).put(0b0110_0000 << 24, 32).put(0, 4).put(0, 32).put(0, 12).put(120, 8);
        unit.ue(0).ue(1).ue(1920).ue(1088);
        unit.flag(true).ue(0).ue(0).ue(0).ue(4);
        unit.ue(0).ue(0).ue(4);
        unit.flag(true).ue(4).ue(2).ue(0);
        unit.ue(0).ue(3).ue(0).ue(3).ue(1).ue(1);
        unit.flag(false).flag(true).flag(true).flag(false);
        write(&mut unit);
        // No long-term references, temporal motion, strong smoothing, nothing after.
        unit.flag(false).flag(true).flag(true).flag(false);
        unit.end(&[])
    }

    /// A picture parameter set with nothing switched on but what `write` adds at its end.
    pub(crate) fn picture_set_unit() -> Vec<u8> {
        let mut unit = Writer::nal(nal::PPS, 1);
        unit.ue(0).ue(0).flag(false).flag(false).put(0, 3).flag(false).flag(false);
        unit.ue(0).ue(0).se(0).flag(false).flag(false).flag(false);
        unit.se(0).se(0).flag(false).flag(false).flag(false).flag(false).flag(false).flag(false);
        unit.flag(true).flag(false).flag(false).flag(false).ue(0).flag(false).flag(false);
        unit.end(&[])
    }

    #[test]
    fn bits_are_read_past_the_bytes_put_in_after_two_zeros() {
        // 0x00 0x00 (0x03) 0x01 0xff: the 3 is not part of the values.
        let mut bits = Bits::new(&[0x00, 0x00, 0x03, 0x01, 0xff]);
        assert_eq!(bits.bits(16), Ok(0));
        assert_eq!(bits.bits(8), Ok(1));
        assert_eq!(bits.bits(4), Ok(0xf));
        assert_eq!(bits.read(), 28);
        assert!(bits.bits(8).is_err(), "past the end");
        // A 3 after two zeros that came before a byte was begun is left out as well, so a
        // header that ends on two zero bytes gives the place of the data after the 3.
        let mut bits = Bits::new(&[0x80, 0x00, 0x00, 0x03, 0x02]);
        assert!(bits.flag().unwrap());
        bits.skip(7 + 16).unwrap();
        assert_eq!(bits.at, 4);
        assert_eq!(bits.bits(8), Ok(2));
    }

    #[test]
    fn exp_golomb_values_are_read_as_written() {
        let mut written = Writer::default();
        for value in [0, 1, 2, 7, 8, 255, 65_535, 1 << 20] {
            written.ue(value);
        }
        for value in [0, 1, -1, 2, -2, 127, -128, 30_000] {
            written.se(value);
        }
        let bytes = written.end(&[]);
        let mut bits = Bits::new(&bytes);
        for value in [0, 1, 2, 7, 8, 255, 65_535, 1 << 20] {
            assert_eq!(bits.ue(), Ok(value));
        }
        for value in [0, 1, -1, 2, -2, 127, -128, 30_000] {
            assert_eq!(bits.se(), Ok(value));
        }
        assert_eq!(bits_for(1), 0);
        assert_eq!(bits_for(2), 1);
        assert_eq!(bits_for(5), 3);
        assert_eq!(bits_for(510), 9);
        assert!(Bits::new(&[0, 0, 0, 0, 0, 0]).ue().is_err(), "no end to the zeros");
    }

    #[test]
    fn an_access_units_nal_units_come_without_start_codes_or_the_zeros_between() {
        let unit = [0, 0, 0, 1, 0x40, 1, 9, 0, 0, 0, 1, 0x42, 1, 7, 0, 0, 1, 0x26, 1, 0xaf];
        let nals: Vec<&[u8]> = nal_units(&unit).collect();
        assert_eq!(nals, [&[0x40, 1, 9][..], &[0x42, 1, 7], &[0x26, 1, 0xaf]]);
        assert_eq!(nal_header(nals[1]), Some((33, 0, 1)));
        assert_eq!(nal_header(nals[2]), Some((nal::IDR_W_RADL, 0, 1)));
        assert_eq!(nal_units(&[1, 2, 3]).count(), 0, "no start code, no unit");
    }

    #[test]
    fn the_standards_own_lists_are_laid_out_by_rows() {
        let lists = ScalingLists::defaults();
        // (Its first row, its last, and that it is the same across its diagonal.)
        assert_eq!(lists.by_8[0][..8], [16, 16, 16, 16, 17, 18, 21, 24]);
        assert_eq!(lists.by_8[0][56..], [24, 25, 29, 36, 47, 65, 88, 115]);
        assert_eq!(lists.by_32[1][56..], [24, 25, 28, 33, 41, 54, 71, 91]);
        for list in [&lists.by_8[0], &lists.by_8[3]] {
            for (row, column) in (0..8).flat_map(|row| (0..8).map(move |column| (row, column))) {
                assert_eq!(list[row * 8 + column], list[column * 8 + row]);
            }
        }
        assert_eq!(diagonal::<16>(4), [0, 4, 1, 8, 5, 2, 12, 9, 6, 3, 13, 10, 7, 14, 11, 15]);
    }

    #[test]
    fn a_sequence_parameter_set_says_the_pictures_size_and_reference_sets() {
        let unit = sequence_unit(|unit| {
            // Three sets: two pictures before and one after; the same moved by one; none.
            unit.ue(3);
            unit.ue(2).ue(1).ue(0).flag(true).ue(1).flag(false).ue(0).flag(true);
            // From the set before (step -1): each of its three pictures and its own, all used.
            unit.flag(true).flag(true).ue(0).flag(true).flag(true).flag(true).flag(true);
            unit.flag(false).ue(0).ue(0);
        });
        let sequence = Sequence::read(&unit).expect("a sequence parameter set");
        assert_eq!((sequence.coded, sequence.shown), ((1920, 1088), (1920, 1080)));
        assert!(sequence.cropped_from_corner);
        assert_eq!((sequence.depth, sequence.order_bits), (0, 8));
        assert_eq!((sequence.holds, sequence.reorders, sequence.latency), (4, 2, 0));
        assert_eq!(sequence.tree_blocks(), (30, 17));
        assert!(sequence.sample_adaptive_offset && sequence.temporal_motion && sequence.scaling.is_none());
        assert_eq!(sequence.short_terms[0].before, [(-1, true), (-3, false)]);
        assert_eq!(sequence.short_terms[0].after, [(1, true)]);
        // Moved one back: -1 → -2, -3 → -4, the source's own picture at -1; +1 lands on the
        // picture itself and is dropped.
        assert_eq!(sequence.short_terms[1].before, [(-1, true), (-2, true), (-4, true)]);
        assert!(sequence.short_terms[1].after.is_empty());
        assert_eq!(sequence.short_terms[2], ShortTerm::default());
    }

    #[test]
    fn streams_the_decoder_does_not_take_are_refused_with_their_reason() {
        // 4:2:2 colour.
        let mut unit = Writer::nal(nal::SPS, 1);
        unit.put(0, 4).put(0, 3).flag(true);
        unit.put(0, 3).put(1, 5).put(0b0110_0000 << 24, 32).put(0, 4).put(0, 32).put(0, 12).put(120, 8);
        unit.ue(0).ue(2);
        let refused = Sequence::read(&unit.end(&[])).unwrap_err();
        assert!(refused.contains("4:2:0"), "{refused}");
        // The range extensions' profile.
        let mut unit = Writer::nal(nal::SPS, 1);
        unit.put(0, 4).put(0, 3).flag(true);
        unit.put(0, 3).put(4, 5).put(0b0000_1000 << 24, 32).put(0, 4).put(0, 32).put(0, 12).put(120, 8);
        let refused = Sequence::read(&unit.end(&[])).unwrap_err();
        assert!(refused.contains("profile 4"), "{refused}");
        // Cut short.
        let whole = sequence_unit(|unit| {
            unit.ue(0);
        });
        assert!(Sequence::read(&whole[..12]).is_err());
        // More reference sets than the standard has.
        let many = sequence_unit(|unit| {
            unit.ue(65);
        });
        assert!(Sequence::read(&many).unwrap_err().contains("reference sets"));
    }

    #[test]
    fn a_slice_header_says_where_its_data_starts_in_the_bytes_as_given() {
        let sequence = Sequence::read(&sequence_unit(|unit| {
            unit.ue(1).ue(1).ue(0).ue(0).flag(true);
        }))
        .unwrap();
        let set = PictureSet::read(&picture_set_unit()).unwrap();
        assert!(!set.deblocking_control && set.filter_across_slices && set.tiles.is_none());
        // An IDR picture's only slice: I, no offsets, quantiser +3.
        let mut unit = Writer::nal(nal::IDR_W_RADL, 1);
        unit.flag(true).flag(false).ue(0).ue(u32::from(SLICE_I)).flag(true).flag(false).se(3).flag(true);
        let bytes = unit.end(&[0xaa, 0xbb]);
        let slice = Slice::read(&bytes, &sequence, &set, None).expect("a slice header");
        assert!(slice.first && !slice.dependent && slice.output);
        assert_eq!((slice.kind, slice.qp_delta, slice.sao), (SLICE_I, 3, [true, false]));
        assert_eq!(&bytes[slice.data_at..], [0xaa, 0xbb]);
        assert_eq!(Slice::peek(&bytes), Ok((true, 0)));
        // A P picture's slice: order 5, the sequence's set, one reference, and a header
        // extension of three zero bytes, which take a 3 in the bytes.
        let set = PictureSet { slice_extension: true, ..set };
        let mut unit = Writer::nal(1, 1);
        unit.flag(true).ue(0).ue(u32::from(SLICE_P)).put(5, 8).flag(true).flag(true);
        unit.flag(false).flag(false).flag(false).ue(0).se(0).flag(false).ue(3).put(0, 24);
        let bytes = unit.end(&[1, 2, 3]);
        assert!(bytes.windows(3).any(|three| three == [0, 0, 3]), "{bytes:?}");
        let slice = Slice::read(&bytes, &sequence, &set, None).expect("a slice header");
        assert!(!slice.filter_across_slices);
        assert_eq!((slice.kind, slice.order_low, slice.references), (SLICE_P, 5, [1, 0]));
        assert_eq!(slice.short_term.before, [(-1, true)]);
        assert!(slice.temporal_motion && slice.collocated_from_first);
        assert_eq!(&bytes[slice.data_at..], [1, 2, 3]);
        assert_eq!(slice.used_references(), 1);
        assert!(Slice::read(&bytes[..4], &sequence, &set, None).is_err(), "cut short");
    }
}
