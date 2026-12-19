//! What the kernel's stateless HEVC decoders are told with each picture (V4L2's
//! `V4L2_CID_STATELESS_HEVC_…` controls), as the bytes of the kernel's structures
//! (`include/uapi/linux/v4l2-controls.h`, as Linux 6.12 has them; they have been the same since
//! 6.0, when the kernel settled them). Each structure is written field by field at the
//! kernel's places, which the tests hold to the sizes and places a Raspberry Pi 5's own
//! compiler gave for them.

use super::{
    ListWeights, MOST_HELD, MOST_TILE_COLUMNS, MOST_TILE_ROWS, PictureSet, Read, ScalingLists, Sequence, Slice,
};

/// The bytes of one slice's structure; the others' are in the tests.
pub(crate) const SLICE_BYTES: usize = 280;

/// The bytes of one structure, in the processor's order (little-endian, as every system this
/// runs on is).
#[derive(Default)]
struct Out(Vec<u8>);

impl Out {
    fn u8(&mut self, value: u8) -> &mut Out {
        self.0.push(value);
        self
    }
    fn i8(&mut self, value: i8) -> &mut Out {
        self.0.push(value as u8);
        self
    }
    fn u16(&mut self, value: u16) -> &mut Out {
        self.0.extend_from_slice(&value.to_le_bytes());
        self
    }
    fn u32(&mut self, value: u32) -> &mut Out {
        self.0.extend_from_slice(&value.to_le_bytes());
        self
    }
    fn i32(&mut self, value: i32) -> &mut Out {
        self.0.extend_from_slice(&value.to_le_bytes());
        self
    }
    fn u64(&mut self, value: u64) -> &mut Out {
        self.0.extend_from_slice(&value.to_le_bytes());
        self
    }
    fn zeros(&mut self, count: usize) -> &mut Out {
        self.0.resize(self.0.len() + count, 0);
        self
    }
    fn all(&mut self, bytes: &[u8]) -> &mut Out {
        self.0.extend_from_slice(bytes);
        self
    }
    fn signed(&mut self, values: &[i8]) -> &mut Out {
        self.0.extend(values.iter().map(|value| *value as u8));
        self
    }
    /// `bytes` in a field of `room` bytes, the rest zero.
    fn padded(&mut self, bytes: &[u8], room: usize) -> &mut Out {
        let kept = &bytes[..bytes.len().min(room)];
        self.0.extend_from_slice(kept);
        self.zeros(room - kept.len())
    }
}

/// The flags of a set of bits: each `(bit, whether)`.
fn flags(set: &[(u32, bool)]) -> u64 {
    set.iter().filter(|(_, on)| *on).fold(0, |flags, (bit, _)| flags | (1 << bit))
}

/// `v4l2_ctrl_hevc_sps`.
pub(crate) fn sequence(sequence: &Sequence) -> Vec<u8> {
    let mut out = Out::default();
    out.u8(sequence.video_set).u8(sequence.id);
    out.u16(sequence.coded.0 as u16).u16(sequence.coded.1 as u16);
    out.u8(sequence.depth).u8(sequence.depth).u8(sequence.order_bits - 4);
    out.u8(sequence.holds).u8(sequence.reorders).u8(sequence.latency.min(255) as u8);
    out.u8(sequence.min_coding_block).u8(sequence.coding_block_span);
    out.u8(sequence.min_transform_block).u8(sequence.transform_block_span);
    out.u8(sequence.transform_depth_inter).u8(sequence.transform_depth_intra);
    let pcm = sequence.pcm;
    out.u8(pcm.map_or(0, |pcm| pcm.luma_depth)).u8(pcm.map_or(0, |pcm| pcm.chroma_depth));
    out.u8(pcm.map_or(0, |pcm| pcm.min_block)).u8(pcm.map_or(0, |pcm| pcm.block_span));
    out.u8(sequence.short_terms.len() as u8).u8(sequence.long_terms.len() as u8);
    // (4:2:0, the only sampling read.)
    out.u8(1).u8(sequence.top_layer).zeros(6);
    out.u64(flags(&[
        (1, sequence.scaling.is_some()),
        (2, sequence.asymmetric_partitions),
        (3, sequence.sample_adaptive_offset),
        (4, pcm.is_some()),
        (5, pcm.is_some_and(|pcm| pcm.loop_filter_disabled)),
        (6, sequence.long_terms_allowed),
        (7, sequence.temporal_motion),
        (8, sequence.strong_intra_smoothing),
    ]));
    out.0
}

/// The widths of a picture's tile columns (or the heights of its rows) in coding tree blocks,
/// less one each: `said` for all but the last where the stream says them, else `across`
/// blocks shared out evenly among `count` (H.265 equations 6-3 and 6-4).
fn tile_sizes(count: u8, said: Option<&[u8]>, across: u32) -> Read<Vec<u8>> {
    let count = u32::from(count);
    let sizes: Vec<u32> = match said {
        Some(said) => {
            let taken: u32 = said.iter().map(|size| u32::from(*size) + 1).sum();
            if taken >= across {
                return Err("its tiles are larger than its pictures".to_owned());
            }
            said.iter().map(|size| u32::from(*size) + 1).chain([across - taken]).collect()
        }
        None => (0..count).map(|at| (at + 1) * across / count - at * across / count).collect(),
    };
    if sizes.iter().any(|size| *size == 0 || *size > 256) {
        return Err("its pictures are cut into more tiles than they have blocks".to_owned());
    }
    Ok(sizes.into_iter().map(|size| (size - 1) as u8).collect())
}

/// Where the coding tree block at `address` (counted row by row across the picture) comes
/// in the order a picture's blocks are decoded: tile by tile, and row by row within each
/// (H.265 section 6.5.1). Without tiles the two orders are one.
pub(crate) fn decoded_place(set: &PictureSet, sequence: &Sequence, address: u32) -> Read<u32> {
    let Some(tiles) = &set.tiles else { return Ok(address) };
    let (across, down) = sequence.tree_blocks();
    let said = tiles.sizes.as_ref();
    let widths = tile_sizes(tiles.columns, said.map(|(widths, _)| &widths[..]), across)?;
    let heights = tile_sizes(tiles.rows, said.map(|(_, heights)| &heights[..]), down)?;
    // Where the column (or row) holding `at` starts, and its size.
    let span = |sizes: &[u8], at: u32| -> (u32, u32) {
        let mut from = 0;
        for size in sizes {
            let size = u32::from(*size) + 1;
            if at < from + size {
                return (from, size);
            }
            from += size;
        }
        (from, 1)
    };
    let (x, y) = (address % across, address / across);
    let ((left, width), (top, height)) = (span(&widths, x), span(&heights, y));
    Ok(top * across + left * height + (y - top) * width + (x - left))
}

/// `v4l2_ctrl_hevc_pps`, for a picture of `sequence`.
pub(crate) fn picture_set(set: &PictureSet, sequence: &Sequence) -> Read<Vec<u8>> {
    let mut out = Out::default();
    out.u8(set.id).u8(set.extra_slice_bits).u8(set.references[0]).u8(set.references[1]);
    out.i8(set.qp).u8(set.qp_delta_depth.unwrap_or(0)).i8(set.chroma_qp[0]).i8(set.chroma_qp[1]);
    let (across, down) = sequence.tree_blocks();
    match &set.tiles {
        Some(tiles) => {
            let said = tiles.sizes.as_ref();
            let widths = tile_sizes(tiles.columns, said.map(|(widths, _)| &widths[..]), across)?;
            let heights = tile_sizes(tiles.rows, said.map(|(_, heights)| &heights[..]), down)?;
            out.u8(tiles.columns - 1).u8(tiles.rows - 1);
            out.padded(&widths, MOST_TILE_COLUMNS).padded(&heights, MOST_TILE_ROWS);
        }
        None => {
            out.zeros(2 + MOST_TILE_COLUMNS + MOST_TILE_ROWS);
        }
    }
    out.i8(set.beta).i8(set.tc).u8(set.merge_level).u8(0);
    out.u64(flags(&[
        (0, set.dependent_slices),
        (1, set.output_flag),
        (2, set.sign_hiding),
        (3, set.cabac_init),
        (4, set.constrained_intra),
        (5, set.transform_skip),
        (6, set.qp_delta_depth.is_some()),
        (7, set.slice_chroma_qp),
        (8, set.weighted),
        (9, set.weighted_both),
        (10, set.bypass),
        (11, set.tiles.is_some()),
        (12, set.wavefront),
        // (Without tiles the standard takes the filter to cross them.)
        (13, set.tiles.as_ref().is_none_or(|tiles| tiles.filter_across)),
        (14, set.filter_across_slices),
        (15, set.deblocking_override),
        (16, set.deblocking_disabled),
        (17, set.lists_modification),
        (18, set.slice_extension),
        (19, set.deblocking_control),
    ]));
    Ok(out.0)
}

/// `v4l2_ctrl_hevc_scaling_matrix`.
pub(crate) fn scaling(lists: &ScalingLists) -> Vec<u8> {
    let mut out = Out::default();
    for list in &lists.by_4 {
        out.all(list);
    }
    for list in lists.by_8.iter().chain(&lists.by_16).chain(&lists.by_32) {
        out.all(list);
    }
    out.all(&lists.dc_16).all(&lists.dc_32);
    out.0
}

/// A picture the decoder holds that the picture being decoded, or one after it, is predicted
/// from (`v4l2_hevc_dpb_entry`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Kept {
    /// The time its buffer was given to the decoder with, in nanoseconds: how the kernel
    /// finds the buffer.
    pub(crate) time: u64,
    pub(crate) long_term: bool,
    pub(crate) order: i32,
}

/// What holds for a whole picture (`v4l2_ctrl_hevc_decode_params`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Decode {
    pub(crate) order: i32,
    pub(crate) short_term_bits: u16,
    pub(crate) long_term_bits: u16,
    /// 16 at most.
    pub(crate) kept: Vec<Kept>,
    /// The references the picture uses, as places in `kept`: shown before it, shown after it,
    /// and long-term.
    pub(crate) before: Vec<u8>,
    pub(crate) after: Vec<u8>,
    pub(crate) long: Vec<u8>,
    pub(crate) short_term_source: u8,
    pub(crate) irap: bool,
    pub(crate) idr: bool,
    pub(crate) no_output_of_prior: bool,
}

pub(crate) fn decode(decode: &Decode) -> Vec<u8> {
    let mut out = Out::default();
    let kept = &decode.kept[..decode.kept.len().min(MOST_HELD)];
    out.i32(decode.order).u16(decode.short_term_bits).u16(decode.long_term_bits);
    out.u8(kept.len() as u8);
    for list in [&decode.before, &decode.after, &decode.long] {
        out.u8(list.len().min(MOST_HELD) as u8);
    }
    for list in [&decode.before, &decode.after, &decode.long] {
        out.padded(list, MOST_HELD);
    }
    out.u8(decode.short_term_source).zeros(3);
    for kept in kept {
        out.u64(kept.time).u8(u8::from(kept.long_term)).u8(0).u16(0).i32(kept.order);
    }
    out.zeros((MOST_HELD - kept.len()) * 16);
    out.u64(flags(&[(0, decode.irap), (1, decode.idr), (2, decode.no_output_of_prior)]));
    out.0
}

/// One slice of a picture, as it lies in the bytes handed to the decoder.
pub(crate) struct SliceIn<'a> {
    pub(crate) header: &'a Slice,
    /// Where the slice ends in the bytes handed over, in bits, and where its data starts, in
    /// bytes.
    pub(crate) end_bits: u32,
    pub(crate) data_at: u32,
    pub(crate) nal_kind: u8,
    pub(crate) layer_plus_one: u8,
    /// The picture's place in the order shown.
    pub(crate) order: i32,
    /// Each list's references, as places among the pictures kept ([`Decode::kept`]).
    pub(crate) lists: [[u8; 16]; 2],
}

fn list_weights(out: &mut Out, weights: &ListWeights) {
    out.signed(&weights.luma_weight).signed(&weights.luma_offset);
    for pair in weights.chroma_weight.iter().chain(&weights.chroma_offset) {
        out.signed(pair);
    }
}

/// Adds one `v4l2_ctrl_hevc_slice_params` to `into` (the kernel takes a picture's as an array).
pub(crate) fn slice(into: &mut Vec<u8>, slice: &SliceIn<'_>) {
    let header = slice.header;
    let mut out = Out(std::mem::take(into));
    out.u32(slice.end_bits).u32(slice.data_at).u32(header.entry_points);
    out.u8(slice.nal_kind).u8(slice.layer_plus_one).u8(header.kind).u8(0);
    out.i32(slice.order);
    out.u8(header.references[0].saturating_sub(1)).u8(header.references[1].saturating_sub(1));
    out.u8(header.collocated).u8(header.five_minus_merge_candidates);
    out.i8(header.qp_delta).i8(header.chroma_qp[0]).i8(header.chroma_qp[1]).zeros(3);
    out.i8(header.beta).i8(header.tc);
    // (A whole frame, never one field of two.)
    out.u8(0).zeros(3);
    out.u32(header.address);
    out.all(&slice.lists[0]).all(&slice.lists[1]);
    out.u16(header.short_term_bits).u16(header.long_term_bits);
    let weights = header.weights.unwrap_or_default();
    list_weights(&mut out, &weights.lists[0]);
    list_weights(&mut out, &weights.lists[1]);
    out.u8(weights.luma_denominator).i8(weights.chroma_denominator_delta);
    out.zeros(2);
    out.u64(flags(&[
        (0, header.sao[0]),
        (1, header.sao[1]),
        (2, header.temporal_motion),
        (3, header.mvd_l1_zero),
        (4, header.cabac_init),
        (5, header.collocated_from_first),
        (7, header.deblocking_disabled),
        (8, header.filter_across_slices),
        (9, header.dependent),
    ]));
    *into = out.0;
}

#[cfg(test)]
mod tests {
    use super::super::tests::{picture_set_unit, sequence_unit};
    use super::super::{SLICE_B, Tiles, Weights};
    use super::*;

    const SEQUENCE_BYTES: usize = 40;
    const PICTURE_SET_BYTES: usize = 64;
    const DECODE_BYTES: usize = 328;
    const SCALING_BYTES: usize = 1000;

    #[test]
    fn a_blocks_place_among_tiles_is_counted_tile_by_tile() {
        // 1920 x 1088 in blocks of 64: 30 across, 17 down.
        let sequence = Sequence::read(&sequence_unit(|unit| {
            unit.ue(0);
        }))
        .unwrap();
        assert_eq!(sequence.tree_blocks(), (30, 17));
        let set = PictureSet::read(&picture_set_unit()).unwrap();
        assert_eq!(decoded_place(&set, &sequence, 77).unwrap(), 77, "no tiles: as counted");
        // Two columns (15 wide each), three rows (5, 6 and 6 high).
        let tiles = Tiles { columns: 2, rows: 3, sizes: None, filter_across: true };
        let set = PictureSet { tiles: Some(tiles), ..set };
        let place = |x: u32, y: u32| decoded_place(&set, &sequence, y * 30 + x).unwrap();
        assert_eq!((place(0, 0), place(14, 0), place(0, 1), place(14, 4)), (0, 14, 15, 74));
        // The second tile follows the whole first, though its first block is the 16th counted.
        assert_eq!((place(15, 0), place(29, 4)), (75, 149));
        assert_eq!((place(0, 5), place(15, 5), place(29, 16)), (150, 240, 509));
        // Said sizes: a first column of 4, a first row of 2.
        let tiles = Tiles { columns: 2, rows: 2, sizes: Some((vec![3], vec![1])), filter_across: true };
        let set = PictureSet { tiles: Some(tiles), ..set };
        let place = |x: u32, y: u32| decoded_place(&set, &sequence, y * 30 + x).unwrap();
        assert_eq!((place(3, 1), place(4, 0), place(29, 1), place(0, 2), place(4, 2)), (7, 8, 59, 60, 120));
    }

    fn sequence_read() -> Sequence {
        Sequence::read(&sequence_unit(|unit| {
            unit.ue(1).ue(1).ue(0).ue(0).flag(true);
        }))
        .unwrap()
    }

    fn u32_at(bytes: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
    }

    fn u64_at(bytes: &[u8], at: usize) -> u64 {
        u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
    }

    #[test]
    fn a_sequence_is_written_at_the_kernels_places() {
        let bytes = sequence(&sequence_read());
        assert_eq!(bytes.len(), SEQUENCE_BYTES);
        assert_eq!(u16::from_le_bytes([bytes[2], bytes[3]]), 1920);
        assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), 1088);
        // Order bits less 4, pictures held less one, decoded ahead, latency.
        assert_eq!(bytes[8..12], [4, 4, 2, 0]);
        // Block sizes, then the transform depths.
        assert_eq!(bytes[12..18], [0, 3, 0, 3, 1, 1]);
        // One reference set, no long-term ones, 4:2:0, one temporal layer.
        assert_eq!(bytes[22..26], [1, 0, 1, 0]);
        // Asymmetric partitions, sample adaptive offset, temporal motion, strong smoothing.
        assert_eq!(u64_at(&bytes, 32), (1 << 2) | (1 << 3) | (1 << 7) | (1 << 8));
    }

    #[test]
    fn a_picture_set_is_written_with_every_tiles_size() {
        let sequence = sequence_read();
        let mut set = PictureSet::read(&picture_set_unit()).unwrap();
        let bytes = picture_set(&set, &sequence).unwrap();
        assert_eq!(bytes.len(), PICTURE_SET_BYTES);
        // The filter crosses slices, and (no tiles) tiles.
        assert_eq!(u64_at(&bytes, 56), (1 << 13) | (1 << 14));
        // 30 x 17 blocks in four even columns and two rows the stream says.
        set.tiles = Some(Tiles { columns: 4, rows: 2, sizes: None, filter_across: false });
        (set.beta, set.tc, set.merge_level) = (-2, 3, 1);
        let bytes = picture_set(&set, &sequence).unwrap();
        assert_eq!(bytes[8..10], [3, 1]);
        assert_eq!(bytes[10..14], [6, 7, 6, 7], "7, 8, 7 and 8 blocks wide");
        assert_eq!(bytes[30..32], [7, 8], "8 and 9 blocks tall");
        assert_eq!(bytes[52..56], [0xfe, 3, 1, 0]);
        assert_eq!(u64_at(&bytes, 56), (1 << 11) | (1 << 14));
        set.tiles = Some(Tiles { columns: 3, rows: 1, sizes: Some((vec![9, 9], vec![])), filter_across: true });
        let bytes = picture_set(&set, &sequence).unwrap();
        assert_eq!(bytes[10..13], [9, 9, 9], "10, 10 and what is left");
        assert_eq!(bytes[30], 16);
        set.tiles = Some(Tiles { columns: 2, rows: 1, sizes: Some((vec![29], vec![])), filter_across: true });
        assert!(picture_set(&set, &sequence).is_err(), "nothing left for the last column");
    }

    #[test]
    fn a_pictures_references_are_written_at_the_kernels_places() {
        let bytes = decode(&Decode {
            order: -3,
            short_term_bits: 9,
            long_term_bits: 2,
            kept: vec![
                Kept { time: 7000, long_term: false, order: -4 },
                Kept { time: 9000, long_term: true, order: 8 },
            ],
            before: vec![0],
            after: vec![],
            long: vec![1],
            short_term_source: 3,
            irap: true,
            idr: false,
            no_output_of_prior: true,
        });
        assert_eq!(bytes.len(), DECODE_BYTES);
        assert_eq!(u32_at(&bytes, 0) as i32, -3);
        assert_eq!(bytes[4..12], [9, 0, 2, 0, 2, 1, 0, 1]);
        assert_eq!((bytes[12], bytes[44], bytes[60]), (0, 1, 3));
        assert_eq!(u64_at(&bytes, 64), 7000);
        assert_eq!((bytes[72], u32_at(&bytes, 76) as i32), (0, -4));
        assert_eq!((u64_at(&bytes, 80), bytes[88], u32_at(&bytes, 92)), (9000, 1, 8));
        assert_eq!(u64_at(&bytes, 320), 0b101);
    }

    #[test]
    fn a_slice_is_written_at_the_kernels_places() {
        let sequence = sequence_read();
        let set = PictureSet::read(&picture_set_unit()).unwrap();
        let mut unit = super::super::tests::Writer::nal(1, 1);
        unit.flag(true).ue(0).ue(u32::from(SLICE_B)).put(5, 8).flag(true).flag(true);
        // No offsets; counts not said; nothing at zero; collocated from the first list.
        unit.flag(false).flag(false).flag(false).flag(false).flag(true).ue(1).se(-2).flag(true);
        let bytes = unit.end(&[9, 9]);
        let mut header = Slice::read(&bytes, &sequence, &set, None).unwrap();
        let mut weights = Weights { luma_denominator: 6, chroma_denominator_delta: -1, ..Weights::default() };
        weights.lists[0].luma_weight[0] = -5;
        weights.lists[1].chroma_offset[15] = [7, -8];
        header.weights = Some(weights);
        let mut lists = [[0; 16]; 2];
        (lists[0][0], lists[1][0]) = (2, 1);
        let mut written = vec![0xee];
        let slice_in =
            SliceIn { header: &header, end_bits: 4096, data_at: 17, nal_kind: 1, layer_plus_one: 1, order: 261, lists };
        slice(&mut written, &slice_in);
        assert_eq!(written.len(), 1 + SLICE_BYTES);
        let bytes = &written[1..];
        assert_eq!((u32_at(bytes, 0), u32_at(bytes, 4), u32_at(bytes, 8)), (4096, 17, 0));
        assert_eq!(bytes[12..16], [1, 1, SLICE_B, 0]);
        assert_eq!(u32_at(bytes, 16), 261);
        // One reference in each list, the collocated one, a merge candidate fewer, quantiser -2.
        assert_eq!(bytes[20..25], [0, 0, 0, 1, 0xfe]);
        assert_eq!((bytes[40], bytes[56]), (2, 1));
        assert_eq!((bytes[76], bytes[76 + 96 + 94], bytes[76 + 96 + 95]), (0xfb, 7, 0xf8));
        assert_eq!(bytes[76 + 192..76 + 194], [6, 0xff]);
        // Temporal motion, collocated from the first list, the filter across slices.
        assert_eq!(u64_at(bytes, 272), (1 << 2) | (1 << 5) | (1 << 8));
    }

    #[test]
    fn scaling_lists_fill_the_kernels_structure() {
        let bytes = scaling(&ScalingLists::defaults());
        assert_eq!(bytes.len(), SCALING_BYTES);
        assert_eq!((bytes[0], bytes[96], bytes[96 + 63], bytes[999]), (16, 16, 115, 16));
        assert_eq!(bytes[96 + 6 * 64 + 6 * 64 + 2 * 64 - 1], 91, "the last value of the largest blocks' second list");
    }
}
