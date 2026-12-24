//! What follows from a stream's headers for each of its pictures: its place in the order shown,
//! which of the pictures decoded before it are kept for it and for those after it, in what
//! order they are referred to, and which pictures are due to be shown once it is decoded
//! (ITU-T H.265, sections 8.3 and C.5.2). The decoder itself only decodes: it is told all
//! this with each picture ([`super::controls`]).
//!
//! A picture is known here by a stamp, a number of its own. Whoever drives the decoder gives
//! the picture's buffer that stamp as its time, in microseconds, which is how the kernel
//! finds a picture another is predicted from.

use std::sync::Arc;

use super::controls::{self, Decode, Kept, SliceIn};
use super::{MOST_HELD, PictureSet, Read, SLICE_I, Sequence, Slice, nal, nal_header, nal_units};

/// How a held picture is referred to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reference {
    No,
    ShortTerm,
    LongTerm,
}

/// A decoded picture that is kept: one a later picture is predicted from, or one whose turn
/// to be shown has not come.
#[derive(Clone, Copy, Debug)]
struct Held {
    stamp: u64,
    order: i32,
    reference: Reference,
    /// Its turn to be shown has not come.
    waits: bool,
    /// How many pictures shown after it have been decoded since.
    passed: u32,
}

/// One picture to decode, with everything the decoder is told about it.
pub(crate) struct Picture {
    pub(crate) stamp: u64,
    /// Its slices, one after the other.
    pub(crate) data: Vec<u8>,
    /// The kernel's structures: the sequence's, the picture set's, the picture's, one for each
    /// slice, and the scaling lists' where the stream scales by lists.
    pub(crate) sequence: Vec<u8>,
    pub(crate) picture_set: Vec<u8>,
    pub(crate) decode: Vec<u8>,
    pub(crate) slices: Vec<u8>,
    pub(crate) scaling: Option<Vec<u8>>,
    /// How its sequence's pictures are decoded and shown.
    pub(crate) facts: Facts,
}

/// What every picture of a sequence has alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Facts {
    pub(crate) coded: (u32, u32),
    pub(crate) shown: (u32, u32),
    pub(crate) ten_bit: bool,
    /// How many pictures the decoder holds for the stream at most, the one being decoded
    /// among them.
    pub(crate) holds: usize,
}

/// The most slices a picture is handed over in: the most the standard's highest level allows
/// (600 slice segments, at level 6 and above).
pub(crate) const MOST_SLICES: usize = 600;

/// One stream's pictures, as its access units come.
pub(crate) struct Stream {
    sequences: Vec<Option<Arc<Sequence>>>,
    sets: Vec<Option<Arc<PictureSet>>>,
    held: Vec<Held>,
    /// The low and high parts of the place in the order shown of the last picture others
    /// count theirs from.
    before: (i32, i32),
    /// The next picture starts a sequence: the first, the one after a sequence's end, or the
    /// one decoding goes on from at another place ([`Stream::again`]).
    starts: bool,
    /// The pictures that lead the sequence's first but need pictures from before it are left
    /// out.
    drops_leading: bool,
    stamps: u64,
}

impl Stream {
    pub(crate) fn new() -> Stream {
        Stream {
            sequences: vec![None; 16],
            sets: vec![None; 64],
            held: Vec::new(),
            before: (0, 0),
            starts: true,
            drops_leading: false,
            stamps: 0,
        }
    }

    /// Whether a picture is still kept for decoding others or for its turn to be shown.
    pub(crate) fn holds(&self, stamp: u64) -> bool {
        self.held.iter().any(|held| held.stamp == stamp)
    }

    /// The stream goes on from another place (a seek, or a video going round): nothing held is
    /// kept or shown, and decoding starts at the next picture a stream can start from.
    pub(crate) fn again(&mut self) {
        self.held.clear();
        self.starts = true;
    }

    /// The stream has ended: the pictures whose turn had not come, in the order shown.
    pub(crate) fn end(&mut self) -> Vec<u64> {
        let mut out = Vec::new();
        while self.bump(&mut out) {}
        self.held.clear();
        self.starts = true;
        out
    }

    /// Takes one access unit (Annex B). Gives the picture to decode, if the unit holds one
    /// that is decoded, and adds to `out` the pictures whose turn to be shown has come, in
    /// that order (the unit's own may be among them).
    pub(crate) fn unit(&mut self, unit: &[u8], out: &mut Vec<u64>) -> Read<Option<Picture>> {
        let mut slices = Vec::new();
        let mut ends = false;
        for unit in nal_units(unit) {
            let Some((kind, layer, layer_plus_one)) = nal_header(unit) else { continue };
            // (Only the base layer is decoded.)
            if layer != 0 || layer_plus_one == 0 || unit.len() < 3 {
                continue;
            }
            match kind {
                // (No more are gathered than a picture may have: one too many says so below.)
                kind if nal::is_slice(kind) && slices.len() > MOST_SLICES => {}
                nal::SPS => {
                    let sequence = Sequence::read(unit).map_err(|e| format!("its sequence parameter set: {e}"))?;
                    let id = usize::from(sequence.id);
                    self.sequences[id] = Some(Arc::new(sequence));
                }
                nal::PPS => {
                    let set = PictureSet::read(unit).map_err(|e| format!("its picture parameter set: {e}"))?;
                    let id = usize::from(set.id);
                    self.sets[id] = Some(Arc::new(set));
                }
                nal::END_OF_SEQUENCE | nal::END_OF_STREAM => ends = true,
                kind if nal::is_slice(kind) => slices.push(unit),
                _ => {}
            }
        }
        let picture = if slices.is_empty() { None } else { self.picture(&slices, out)? };
        if ends {
            // The sequence is over: its pictures whose turn had not come are all shown, and
            // the next picture starts another.
            while self.bump(out) {}
            self.held.clear();
            self.starts = true;
        }
        Ok(picture)
    }

    fn picture(&mut self, slices: &[&[u8]], out: &mut Vec<u64>) -> Read<Option<Picture>> {
        let (kind, _, layer_plus_one) = nal_header(slices[0]).ok_or("a slice of no bytes")?;
        let (first, set) = Slice::peek(slices[0]).map_err(|e| format!("a slice header: {e}"))?;
        if !first {
            return Err("an access unit starts part way into its picture".to_owned());
        }
        let set = self.sets[usize::from(set)].clone().ok_or("a picture names a parameter set that did not come")?;
        let sequence = self.sequences[usize::from(set.sequence)]
            .clone()
            .ok_or("a picture's sequence parameter set did not come")?;
        if !sequence.cropped_from_corner {
            return Err("the part of its pictures that is shown does not start at their corner".to_owned());
        }
        let (irap, idr) = (nal::is_irap(kind), nal::is_idr(kind));
        if self.starts && !irap {
            // (Not a picture decoding can start at.)
            return Ok(None);
        }
        let starts = irap && (idr || kind <= nal::BLA_N_LP || self.starts);
        if nal::is_rasl(kind) && self.drops_leading {
            return Ok(None);
        }
        if slices.len() > MOST_SLICES {
            return Err(format!("a picture of {} slices, over {MOST_SLICES}", slices.len()));
        }
        let mut headers: Vec<Slice> = Vec::with_capacity(slices.len());
        let mut place_before = None;
        for (at, unit) in slices.iter().enumerate() {
            if nal_header(unit).map(|header| header.0) != Some(kind) {
                return Err("a picture's slices are of two kinds".to_owned());
            }
            let header =
                Slice::read(unit, &sequence, &set, headers.last()).map_err(|e| format!("a slice header: {e}"))?;
            if header.first != (at == 0) || header.picture_set != set.id {
                return Err("an access unit holds more than one picture".to_owned());
            }
            // (In the order blocks are decoded, which among tiles is not the order they are
            // counted in.)
            let place = controls::decoded_place(&set, &sequence, header.address)?;
            if place_before.is_some_and(|before| place <= before) {
                return Err("a picture's slices are not in their order".to_owned());
            }
            place_before = Some(place);
            headers.push(header);
        }
        let top = &headers[0];

        // The picture's place in the order shown (H.265 section 8.3.1).
        let turn = 1i32 << sequence.order_bits;
        let low = if idr { 0 } else { top.order_low as i32 };
        let high = if idr || starts {
            0
        } else {
            let (before_low, before_high) = self.before;
            if low < before_low && before_low - low >= turn / 2 {
                before_high.saturating_add(turn)
            } else if low > before_low && low - before_low > turn / 2 {
                before_high.saturating_sub(turn)
            } else {
                before_high
            }
        };
        let order = high.saturating_add(low);

        // Which held pictures it and those after it are predicted from (section 8.3.2): the
        // stamps of those it uses itself, and how each held picture is referred to from now.
        if starts {
            for held in &mut self.held {
                held.reference = Reference::No;
            }
        }
        let (mut before, mut after, mut long) = (Vec::new(), Vec::new(), Vec::new());
        let mut marks: Vec<(u64, Reference)> = Vec::new();
        if !idr {
            for (list, into) in [(&top.short_term.before, &mut before), (&top.short_term.after, &mut after)] {
                for (apart, used) in list {
                    let wanted = order.saturating_add(*apart);
                    let found = self
                        .held
                        .iter()
                        .find(|held| held.reference == Reference::ShortTerm && held.order == wanted)
                        .map(|held| held.stamp);
                    marks.extend(found.map(|stamp| (stamp, Reference::ShortTerm)));
                    if *used {
                        into.push(found);
                    }
                }
            }
            for named in &top.long_terms {
                let found = match named.turns {
                    Some(turns) => {
                        let wanted =
                            i64::from(order) - i64::from(turns) * i64::from(turn) - i64::from(order & (turn - 1))
                                + i64::from(named.low);
                        self.held.iter().find(|held| held.reference != Reference::No && i64::from(held.order) == wanted)
                    }
                    None => self
                        .held
                        .iter()
                        .find(|held| held.reference != Reference::No && (held.order & (turn - 1)) as u32 == named.low),
                }
                .map(|held| held.stamp);
                marks.extend(found.map(|stamp| (stamp, Reference::LongTerm)));
                if named.used {
                    long.push(found);
                }
            }
        }
        for held in &mut self.held {
            held.reference = marks
                .iter()
                .rev()
                .find(|(stamp, _)| *stamp == held.stamp)
                .map_or(Reference::No, |(_, reference)| *reference);
        }

        // Room for it among the held pictures, and the pictures whose turn has come (C.5.2.2).
        let (reorders, holds) = (usize::from(sequence.reorders), usize::from(sequence.holds) + 1);
        let latest = (sequence.latency != 0).then(|| sequence.latency.saturating_add(u32::from(sequence.reorders)) - 1);
        if starts && !self.held.is_empty() {
            if !(kind == nal::CRA || top.no_output_of_prior) {
                while self.bump(out) {}
            }
            self.held.clear();
        } else {
            self.held.retain(|held| held.waits || held.reference != Reference::No);
            while self.waiting() > reorders || self.late(latest) || self.held.len() >= holds {
                if !self.bump(out) {
                    break;
                }
            }
            // (A stream that keeps more than it said it would: the oldest goes, so that what
            // is held stays within the buffers made for it.)
            while self.held.len() >= holds {
                let oldest = self.held.iter().enumerate().min_by_key(|(_, held)| held.order).map(|(at, _)| at);
                let Some(oldest) = oldest else { break };
                self.held.remove(oldest);
            }
        }

        // What the decoder is told.
        let kept: Vec<Kept> = self
            .held
            .iter()
            .filter(|held| held.reference != Reference::No)
            .take(MOST_HELD)
            .map(|held| Kept {
                time: held.stamp * 1000,
                long_term: held.reference == Reference::LongTerm,
                order: held.order,
            })
            .collect();
        // (A reference that is not held, in a stream cut or damaged, stands as the first kept:
        // the decoder then predicts from the wrong picture, as any decoder must.)
        let place = |stamp: &Option<u64>| -> u8 {
            stamp.and_then(|stamp| kept.iter().position(|kept| kept.time == stamp * 1000)).unwrap_or(0) as u8
        };
        let places = |stamps: &[Option<u64>]| stamps.iter().map(place).collect::<Vec<u8>>();
        // A picture predicted from others with none kept at all (a stream cut, or one that
        // says so on purpose) is not decoded: the decoder would be told of references and
        // given none, which a Raspberry Pi's driver does not check for. The pictures after it
        // that need it go the same way, up to the next one a stream can start at.
        if kept.is_empty() && headers.iter().any(|header| header.kind != SLICE_I) {
            return Ok(None);
        }
        let (before, after, long) = (places(&before), places(&after), places(&long));
        self.stamps += 1;
        let stamp = self.stamps;
        let mut data = Vec::with_capacity(slices.iter().map(|unit| unit.len()).sum());
        let mut slices_out = Vec::with_capacity(slices.len() * controls::SLICE_BYTES);
        for (unit, header) in slices.iter().zip(&headers) {
            let from = data.len();
            data.extend_from_slice(unit);
            let slice_in = SliceIn {
                header,
                end_bits: u32::try_from(data.len() * 8).map_err(|_| "a picture of too many bytes")?,
                data_at: (from + header.data_at) as u32,
                nal_kind: kind,
                layer_plus_one,
                order,
                lists: lists(header, &before, &after, &long),
            };
            controls::slice(&mut slices_out, &slice_in);
        }
        let decode = controls::decode(&Decode {
            order,
            short_term_bits: top.short_term_bits,
            long_term_bits: top.long_term_bits,
            kept,
            before,
            after,
            long,
            short_term_source: top.short_term_source,
            irap,
            idr,
            no_output_of_prior: top.no_output_of_prior,
        });
        let scaling = sequence.scaling.as_ref().map(|own| controls::scaling(set.scaling.as_ref().unwrap_or(own)));
        let picture = Picture {
            stamp,
            data,
            sequence: controls::sequence(&sequence),
            picture_set: controls::picture_set(&set, &sequence)?,
            decode,
            slices: slices_out,
            scaling,
            facts: Facts { coded: sequence.coded, shown: sequence.shown, ten_bit: sequence.depth == 2, holds },
        };

        // The picture is held from now, and those whose turn has come with it go (C.5.2.3).
        // (Nothing above changed what a later unit is read by, so a unit refused leaves the
        // stream as it was but for the pictures let go.)
        if irap {
            self.drops_leading = starts;
        }
        self.starts = false;
        let counted =
            layer_plus_one == 1 && !nal::is_rasl(kind) && !nal::is_radl(kind) && !nal::is_sub_layer_non_reference(kind);
        if counted {
            self.before = (low, high);
        }
        for held in &mut self.held {
            if held.waits && held.order > order {
                held.passed += 1;
            }
        }
        self.held.push(Held { stamp, order, reference: Reference::ShortTerm, waits: top.output, passed: 0 });
        while self.waiting() > reorders || self.late(latest) {
            if !self.bump(out) {
                break;
            }
        }
        Ok(Some(picture))
    }

    fn waiting(&self) -> usize {
        self.held.iter().filter(|held| held.waits).count()
    }

    /// Whether a held picture has waited for its turn as long as the stream lets one.
    fn late(&self, latest: Option<u32>) -> bool {
        latest.is_some_and(|latest| self.held.iter().any(|held| held.waits && held.passed >= latest))
    }

    /// The held picture that is shown first has its turn: added to `out`, and let go unless a
    /// later picture is predicted from it. False when none waits.
    fn bump(&mut self, out: &mut Vec<u64>) -> bool {
        let next = self
            .held
            .iter()
            .enumerate()
            .filter(|(_, held)| held.waits)
            .min_by_key(|(_, held)| held.order)
            .map(|(at, _)| at);
        let Some(next) = next else { return false };
        out.push(self.held[next].stamp);
        self.held[next].waits = false;
        if self.held[next].reference == Reference::No {
            self.held.remove(next);
        }
        true
    }
}

/// A slice's two lists of references, as places among the pictures kept: the references its
/// picture uses (those shown before it, those shown after it and the long-term ones), in the
/// standard's order for each list or the slice's own (H.265 section 8.3.4).
fn lists(header: &Slice, before: &[u8], after: &[u8], long: &[u8]) -> [[u8; 16]; 2] {
    let mut lists = [[0; 16]; 2];
    let total = before.len() + after.len() + long.len();
    if total == 0 {
        return lists;
    }
    for (list, places) in lists.iter_mut().enumerate() {
        let count = usize::from(header.references[list]).min(16);
        let (first, second) = if list == 0 { (before, after) } else { (after, before) };
        let usual: Vec<u8> = first.iter().chain(second).chain(long).copied().collect();
        for (at, place) in places.iter_mut().enumerate().take(count) {
            let pick =
                header.orders[list].as_ref().and_then(|order| order.get(at)).map_or(at, |pick| usize::from(*pick));
            *place = usual[pick % total];
        }
    }
    lists
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Writer, picture_set_unit, sequence_unit};
    use super::super::{SLICE_B, SLICE_P};
    use super::*;

    /// A sequence of one reference set a slice can name (the picture before, and the one
    /// before that kept for later), two pictures decoded ahead, five held.
    fn parameter_sets() -> Vec<u8> {
        let mut unit = vec![0, 0, 0, 1];
        unit.extend(sequence_unit(|unit| {
            unit.ue(1).ue(2).ue(0).ue(0).flag(true).ue(0).flag(false);
        }));
        unit.extend([0, 0, 0, 1]);
        unit.extend(picture_set_unit());
        unit
    }

    /// An access unit of one slice: of `nal_kind`, at `order` (its low eight bits), with the
    /// reference set written by `references` (after the flag that says the slice has its own).
    fn unit_of(nal_kind: u8, slice: u8, order: u32, references: impl FnOnce(&mut Writer)) -> Vec<u8> {
        let mut unit = Writer::nal(nal_kind, 1);
        unit.flag(true);
        if nal::is_irap(nal_kind) {
            unit.flag(false);
        }
        unit.ue(0).ue(u32::from(slice));
        if !nal::is_idr(nal_kind) {
            unit.put(order & 0xff, 8).flag(false);
            references(&mut unit);
            unit.flag(true);
        }
        unit.flag(false).flag(false);
        if slice != SLICE_I {
            unit.flag(false);
            if slice == SLICE_B {
                unit.flag(false).flag(true);
            }
            unit.ue(0);
        }
        unit.se(0).flag(true);
        let mut whole = vec![0, 0, 1];
        whole.extend(unit.end(&[0x55; 8]));
        whole
    }

    /// A reference set of the pictures `before` and `after` (how far each is, all used).
    fn set_of(before: &[u32], after: &[u32]) -> impl FnOnce(&mut Writer) {
        let (before, after) = (before.to_vec(), after.to_vec());
        move |unit: &mut Writer| {
            unit.flag(false).ue(before.len() as u32).ue(after.len() as u32);
            for list in [before, after] {
                let mut at = 0;
                for apart in list {
                    unit.ue(apart - at - 1).flag(true);
                    at = apart;
                }
            }
        }
    }

    /// What the kernel is handed for a picture stays within its structures and the picture's
    /// own bytes, whatever the stream says.
    fn within_bounds(picture: &Picture) {
        assert_eq!((picture.sequence.len(), picture.picture_set.len(), picture.decode.len()), (40, 64, 328));
        assert!(picture.scaling.as_ref().is_none_or(|scaling| scaling.len() == 1000));
        assert!(picture.slices.len().is_multiple_of(280) && picture.slices.len() <= 280 * MOST_SLICES);
        assert!(!picture.slices.is_empty());
        for slice in picture.slices.chunks(280) {
            let (end_bits, data_at) = (u32_at(slice, 0) as usize, u32_at(slice, 4) as usize);
            assert!(end_bits <= picture.data.len() * 8, "a slice ends past the picture's bytes");
            assert!(data_at * 8 < end_bits, "a slice's data starts past its end");
        }
        // How many pictures are kept, and how many of them each kind of reference names.
        assert!(picture.decode[8..12].iter().all(|count| *count <= 16));
        // (A picture predicted from others is given at least one.)
        let predicted = picture.slices.chunks(280).any(|slice| slice[14] != 2);
        assert!(!predicted || picture.decode[8] >= 1, "references named and none given");
        assert!(picture.decode[12..60].iter().all(|place| *place < 16));
        let (coded, shown) = (picture.facts.coded, picture.facts.shown);
        assert!(coded.0 <= 8192 && coded.1 <= 8192 && shown.0 <= coded.0 && shown.1 <= coded.1);
        assert!((1..=17).contains(&picture.facts.holds));
    }

    #[test]
    fn a_stream_with_bits_turned_or_cut_short_is_refused_or_stays_within_bounds() {
        // Decoded I0 P4 B2 b1 P8, with the parameter sets before the first.
        let mut units = vec![parameter_sets()];
        units[0].extend(unit_of(nal::IDR_W_RADL, SLICE_I, 0, |_| ()));
        units.push(unit_of(1, SLICE_P, 4, set_of(&[4], &[])));
        units.push(unit_of(1, SLICE_B, 2, set_of(&[2], &[2])));
        units.push(unit_of(0, SLICE_B, 1, set_of(&[1], &[1, 3])));
        units.push(unit_of(1, SLICE_P, 8, set_of(&[4, 6], &[])));
        // (A generator of its own, so that every run turns the same bits.)
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let (mut decoded, mut refused) = (0, 0);
        for round in 0..6000 {
            let mut stream = Stream::new();
            let mut out = Vec::new();
            for unit in &units {
                let mut unit = unit.clone();
                match round % 3 {
                    // One to four bits turned, anywhere.
                    0 => {
                        for _ in 0..=next() % 4 {
                            let at = (next() % (unit.len() as u64 * 8)) as usize;
                            unit[at / 8] ^= 1 << (at % 8);
                        }
                    }
                    // Cut short.
                    1 => unit.truncate((next() % (unit.len() as u64 + 1)) as usize),
                    // A run of bytes made anything.
                    _ => {
                        let from = (next() % unit.len() as u64) as usize;
                        let to = (from + 1 + (next() % 12) as usize).min(unit.len());
                        unit[from..to].iter_mut().for_each(|byte| *byte = next() as u8);
                    }
                }
                match stream.unit(&unit, &mut out) {
                    Ok(Some(picture)) => {
                        within_bounds(&picture);
                        decoded += 1;
                    }
                    Ok(None) => {}
                    Err(_) => refused += 1,
                }
            }
            let _ = stream.end();
        }
        // (Both happen: the test turns bits that matter and bits that don't.)
        assert!(decoded > 1000 && refused > 1000, "{decoded} decoded, {refused} refused");
    }

    fn u32_at(bytes: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
    }

    fn u64_at(bytes: &[u8], at: usize) -> u64 {
        u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
    }

    #[test]
    fn pictures_come_out_in_the_order_shown_with_their_references_named_by_stamp() {
        let mut stream = Stream::new();
        let mut out = Vec::new();
        // Decoded I0 P4 B2 b1 b3 P8, shown 0 1 2 3 4 8.
        let mut first = parameter_sets();
        first.extend(unit_of(nal::IDR_W_RADL, SLICE_I, 0, |_| ()));
        let i0 = stream.unit(&first, &mut out).unwrap().expect("the first picture");
        assert_eq!((i0.stamp, &out[..]), (1, &[][..]));
        assert_eq!(i0.facts, Facts { coded: (1920, 1088), shown: (1920, 1080), ten_bit: false, holds: 5 });
        assert_eq!((i0.sequence.len(), i0.picture_set.len(), i0.slices.len()), (40, 64, 280));
        assert!(i0.scaling.is_none());
        // The slice's data starts after its header in the bytes handed over.
        let data_at = u32_at(&i0.slices, 4) as usize;
        assert_eq!(&i0.data[data_at..], [0x55; 8]);
        assert_eq!(u32_at(&i0.slices, 0) as usize, i0.data.len() * 8);
        assert_eq!(u64_at(&i0.decode, 320), 0b11, "a picture a stream starts at, of the kind that resets it");

        let p4 = stream.unit(&unit_of(1, SLICE_P, 4, set_of(&[4], &[])), &mut out).unwrap().unwrap();
        assert_eq!(u32_at(&p4.decode, 0), 4);
        assert_eq!((p4.decode[8], p4.decode[9], u64_at(&p4.decode, 64)), (1, 1, 1000), "from the first, by its time");
        assert!(out.is_empty(), "two may be decoded ahead");
        let b2 = stream.unit(&unit_of(1, SLICE_B, 2, set_of(&[2], &[2])), &mut out).unwrap().unwrap();
        assert_eq!(out, [1], "the third waiting sends the first out");
        assert_eq!((b2.decode[8], b2.decode[9], b2.decode[10]), (2, 1, 1));
        // List 0 starts with the picture before, list 1 with the one after.
        let kept = [u64_at(&b2.decode, 64), u64_at(&b2.decode, 80)];
        assert_eq!(kept[usize::from(b2.slices[40])], 1000);
        assert_eq!(kept[usize::from(b2.slices[56])], 2000);
        stream.unit(&unit_of(0, SLICE_B, 1, set_of(&[1], &[1, 3])), &mut out).unwrap().unwrap();
        assert_eq!(out, [1, 4]);
        let b3 = stream.unit(&unit_of(0, SLICE_B, 3, set_of(&[1, 3], &[1])), &mut out).unwrap().unwrap();
        assert_eq!(out, [1, 4, 3]);
        assert!(!stream.holds(4), "shown, and nothing is predicted from it");
        assert!(stream.holds(3) && stream.holds(1), "kept for the pictures after");
        assert_eq!(b3.decode[8], 3);
        stream.unit(&unit_of(1, SLICE_P, 8, set_of(&[4], &[])), &mut out).unwrap().unwrap();
        assert_eq!(out, [1, 4, 3, 5]);
        assert!(!stream.holds(1) && !stream.holds(3), "no longer referred to");
        assert_eq!(stream.end(), [2, 6]);
        assert!(!stream.holds(2));
    }

    #[test]
    fn the_order_goes_on_past_the_end_of_its_low_bits() {
        let mut stream = Stream::new();
        let mut out = Vec::new();
        let mut first = parameter_sets();
        first.extend(unit_of(nal::IDR_N_LP, SLICE_I, 0, |_| ()));
        stream.unit(&first, &mut out).unwrap().unwrap();
        let mut last = 0;
        for order in 1..=300u32 {
            let picture = stream.unit(&unit_of(1, SLICE_P, order, set_of(&[1], &[])), &mut out).unwrap().unwrap();
            last = u32_at(&picture.decode, 0);
        }
        assert_eq!(last, 300, "eight low bits turned over once");
        assert_eq!(out.len(), 301 - 2, "all but the two that may still be decoded ahead of");
        assert!(out.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn decoding_starts_at_a_picture_a_stream_can_start_from() {
        let mut stream = Stream::new();
        let mut out = Vec::new();
        let mut units = parameter_sets();
        units.extend(unit_of(1, SLICE_P, 7, set_of(&[1], &[])));
        assert!(stream.unit(&units, &mut out).unwrap().is_none(), "not a picture to start at");
        // A clean random access picture, then a picture that leads it and needs one from
        // before (left out), then one that follows.
        let cra = stream.unit(&unit_of(nal::CRA, SLICE_I, 40, set_of(&[], &[])), &mut out).unwrap().unwrap();
        assert_eq!(u32_at(&cra.decode, 0), 40);
        assert_eq!(u64_at(&cra.decode, 320), 0b01);
        assert!(stream.unit(&unit_of(nal::RASL_R, SLICE_B, 38, set_of(&[8], &[2])), &mut out).unwrap().is_none());
        let after = stream.unit(&unit_of(1, SLICE_P, 44, set_of(&[4], &[])), &mut out).unwrap().unwrap();
        assert_eq!((after.stamp, after.decode[8]), (2, 1));
        // From another place: what was held is let go unseen, and decoding waits for a start.
        stream.again();
        assert!(!stream.holds(1) && !stream.holds(2));
        assert!(stream.unit(&unit_of(1, SLICE_P, 48, set_of(&[4], &[])), &mut out).unwrap().is_none());
        assert!(out.is_empty());
        let next = stream.unit(&unit_of(nal::IDR_W_RADL, SLICE_I, 0, |_| ()), &mut out).unwrap().unwrap();
        assert_eq!(next.stamp, 3);
    }

    #[test]
    fn a_reference_that_is_not_held_does_not_stop_the_stream() {
        let mut stream = Stream::new();
        let mut out = Vec::new();
        let mut first = parameter_sets();
        first.extend(unit_of(nal::IDR_W_RADL, SLICE_I, 0, |_| ()));
        stream.unit(&first, &mut out).unwrap().unwrap();
        // Predicted from pictures 3 and 5 before it, which never came.
        // With nothing kept to predict it from, it is not decoded; nor is the next, made
        // from it.
        assert!(stream.unit(&unit_of(1, SLICE_P, 6, set_of(&[3, 5], &[])), &mut out).unwrap().is_none());
        assert!(stream.unit(&unit_of(1, SLICE_P, 7, set_of(&[1], &[])), &mut out).unwrap().is_none());
        // A unit that can't be read is refused with its reason, and the stream goes on at the
        // next picture it can start at.
        assert!(stream.unit(&[0, 0, 1, 2, 1, 0xff], &mut out).is_err());
        assert!(stream.unit(&unit_of(nal::IDR_W_RADL, SLICE_I, 0, |_| ()), &mut out).unwrap().is_some());
        // One of two references missing: the picture is decoded, from the one there is.
        stream.unit(&unit_of(1, SLICE_P, 1, set_of(&[1], &[])), &mut out).unwrap().unwrap();
        let lost = stream.unit(&unit_of(1, SLICE_P, 4, set_of(&[2, 3], &[])), &mut out).unwrap().unwrap();
        assert_eq!((lost.decode[8], lost.decode[9]), (1, 2), "one kept, two named");
        assert_eq!(lost.slices[40], 0);
    }

    #[test]
    fn a_slices_own_order_of_its_references_is_followed() {
        let header = |references: [u8; 2], orders: [Option<Vec<u8>>; 2]| {
            let sequence = Sequence::read(&sequence_unit(|unit| {
                unit.ue(0);
            }))
            .unwrap();
            let set = PictureSet::read(&picture_set_unit()).unwrap();
            let mut unit = Writer::nal(nal::IDR_W_RADL, 1);
            unit.flag(true).flag(false).ue(0).ue(u32::from(SLICE_I)).flag(false).flag(false).se(0).flag(true);
            let slice = Slice::read(&unit.end(&[1]), &sequence, &set, None).unwrap();
            Slice { references, orders, ..slice }
        };
        // Two before (places 4 and 5 among those kept), one after (6), one long-term (7).
        let usual = lists(&header([3, 2], [None, None]), &[4, 5], &[6], &[7]);
        assert_eq!(usual[0][..4], [4, 5, 6, 0]);
        assert_eq!(usual[1][..3], [6, 4, 0]);
        // More asked for than there are: they go round.
        let round = lists(&header([6, 0], [None, None]), &[4, 5], &[6], &[7]);
        assert_eq!(round[0][..7], [4, 5, 6, 7, 4, 5, 0]);
        let own = lists(&header([2, 2], [Some(vec![3, 0]), Some(vec![1, 1])]), &[4, 5], &[6], &[7]);
        assert_eq!((own[0][..2].to_vec(), own[1][..2].to_vec()), (vec![7, 4], vec![4, 4]));
        assert_eq!(lists(&header([2, 2], [None, None]), &[], &[], &[]), [[0; 16]; 2]);
    }
}
