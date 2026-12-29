//! The lines of a box where they are not all alike: each has the list, the sign or the number, the
//! indent, the room, the height and the side its paragraph has ([`sp_model::paragraphs`]).

use sp_model::ListStyle;
use sp_model::paragraphs::Counter;

use super::*;

/// How a list's first number is written, by the name the format has for it. `None` for "1.", and for
/// the scripts we don't count in.
pub(super) fn first_number(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "arabicPlain" => "1",
        "arabicParenR" => "1)",
        "arabicParenBoth" => "(1)",
        "alphaLcPeriod" => "a.",
        "alphaLcParenR" => "a)",
        "alphaLcParenBoth" => "(a)",
        "alphaUcPeriod" => "A.",
        "alphaUcParenR" => "A)",
        "alphaUcParenBoth" => "(A)",
        "romanLcPeriod" => "i.",
        "romanLcParenR" => "i)",
        "romanLcParenBoth" => "(i)",
        "romanUcPeriod" => "I.",
        "romanUcParenR" => "I)",
        "romanUcParenBoth" => "(I)",
        _ => return None,
    })
}

/// A dot's sign, one there is in the slides' own typeface, so that it shows on every computer; `None`
/// for the round dot, which stands for all others. In a typeface of pictures a letter stands for one.
pub(super) fn sign_shown(sign: &str, font: Option<&str>) -> Option<String> {
    let sign = sign.chars().next()?;
    // (Such a typeface's signs are written as they are, or moved out of the way of real letters.)
    let place = match u32::from(sign) {
        at @ 0xf020..=0xf0ff => at - 0xf000,
        at => at,
    };
    let font = font.unwrap_or_default().to_ascii_lowercase();
    let shown = match (font.trim(), place) {
        ("wingdings", 0x20..=0xff) => match place {
            0x6e | 0xa7 => '\u{25aa}',
            0x6f | 0x71 | 0x72 | 0xa8 => '\u{25a1}',
            0x73..=0x77 => '\u{25c6}',
            0xa1 => '\u{25cb}',
            0xd8 => '\u{2023}',
            0xe0 | 0xe8 | 0xf0 => '\u{2192}',
            0xfb => '\u{d7}',
            0xfc => '\u{221a}',
            _ => return None,
        },
        ("wingdings 2", 0x20..=0xff) => match place {
            0xa0..=0xa2 => '\u{25aa}',
            _ => return None,
        },
        ("wingdings 3", 0x20..=0xff) => match place {
            0x22 => '\u{2192}',
            0x75 | 0x7d | 0x84 => '\u{25b6}',
            _ => return None,
        },
        ("symbol" | "webdings", 0x20..=0xff) => return None,
        _ => match u32::from(sign) {
            0x2043 => '\u{2013}',
            // The arrows, boxes, stars and checks there are, by those of our own typeface.
            0x2190..=0x2199 | 0x21d0..=0x21d5 | 0x25a0 | 0x25a1 | 0x25aa | 0x25b2 | 0x25b3 | 0x25b6 | 0x25b7 => sign,
            0x25bc | 0x25bd | 0x25c0 | 0x25c1 | 0x25c6 | 0x25c7 | 0x25ca | 0x25cb | 0x25cf | 0x25e6 | 0x2605 => sign,
            0x25ab | 0x25fb | 0x25fd | 0x2610 | 0x274f..=0x2752 => '\u{25a1}',
            0x25fc | 0x25fe => '\u{25a0}',
            0x25ba | 0x27a4 => '\u{25b6}',
            0x25b8 | 0x27a2 | 0x27a3 => '\u{2023}',
            0x274d => '\u{25cb}',
            0x2756 => '\u{25c6}',
            0x2606 | 0x2721..=0x274b => '\u{2605}',
            0x2611 | 0x2705 | 0x2713 | 0x2714 => '\u{221a}',
            0x2715..=0x2718 => '\u{d7}',
            0x2794 | 0x2798..=0x27a1 | 0x27a5..=0x27be => '\u{2192}',
            0x2022 | 0x219a..=0x2bff | 0xe000..=0xf8ff | 0x1f000.. => return None,
            _ if sign.is_control() => return None,
            _ => sign,
        },
    };
    Some(shown.to_string())
}

/// A paragraph as the file lays it out: its settings, how large its largest letters are in points,
/// and whether it has words.
pub(super) struct Laid {
    pub(super) level: Level,
    /// How deep it is among the others.
    pub(super) depth: usize,
    pub(super) size: f64,
    /// How large its smallest letters are.
    pub(super) least: f64,
    /// The colour of its first words and their size.
    pub(super) ahead: (Rgba, f64),
    pub(super) worded: bool,
    /// Its first row has none: no dot or number shows there, but it is counted.
    pub(super) begins_empty: bool,
}

/// How large a dot or a number is: against the words after it, or in points.
#[derive(Clone, Copy)]
pub(super) enum SignSize {
    Share(f64),
    Points(f64),
}

impl Laid {
    /// The room above it and below it, in points.
    fn room(&self, scale: f64) -> [f64; 2] {
        [self.level.before, self.level.after].map(|spacing| match spacing {
            Some((true, share)) => (share * self.size * scale * SINGLE).max(0.0),
            Some((false, points)) => points.max(0.0),
            None => 0.0,
        })
    }

    /// What its dot or number has other than its first words have: a colour, and a size against theirs.
    fn sign_look(&self) -> (Option<Rgba>, Option<f32>) {
        if self.list() == ListStyle::None {
            return (None, None);
        }
        let (colour, size) = self.ahead;
        let share = self.level.sign_size.map(|own| match own {
            SignSize::Share(share) => share,
            SignSize::Points(points) => points / size.max(1.0),
        });
        let share = share.map(|share| (share as f32).clamp(0.25, 4.0)).filter(|share| (share - 1.0).abs() > 0.01);
        // (Before a link: the file's own, or the one its words would have without it.)
        let unlinked = self.level.unlinked;
        let own = self.level.sign_colour.filter(|own| unlinked.is_some() || *own != colour);
        (own.or(unlinked), share)
    }

    fn list(&self) -> ListStyle {
        match self.level.bullet {
            Some(Bullet::Dots) => ListStyle::Bullets,
            Some(Bullet::Numbers) => ListStyle::Numbers,
            _ => ListStyle::None,
        }
    }
}

/// The list a box has, the room between its paragraphs, and what each of its lines sets over the box:
/// nothing at all where they are alike. `line_of` says which paragraph each line is of, and `box_look`
/// how the box itself stands, how high its lines are, and how large its letters, in points.
pub(super) fn looks_of_lines(
    laid: &[Laid],
    line_of: &[usize],
    (align, line_height, letters): (Align, f32, f64),
    scale: f64,
    g: Geometry,
) -> (ListStyle, f32, Vec<ParagraphStyle>) {
    const LONGEST: f32 = 4000.0;
    let shown = &laid[..line_of.last().map_or(0, |last| last + 1).min(laid.len())];
    // A program that knows nothing of the lines' looks shows the box's list: a dot too many, not
    // one lost.
    let many = |list: ListStyle| shown.iter().filter(|own| own.worded && own.list() == list).count();
    let list = match (many(ListStyle::Bullets), many(ListStyle::Numbers)) {
        (0, 0) => ListStyle::None,
        (dots, numbers) if dots >= numbers => ListStyle::Bullets,
        _ => ListStyle::Numbers,
    };
    let rooms: Vec<[f32; 2]> =
        shown.iter().map(|own| own.room(scale).map(|room| g.points(room).min(LONGEST))).collect();
    let gaps: Vec<f32> = rooms.windows(2).map(|two| two[0][1] + two[1][0]).collect();
    let gap = match gaps.len() {
        0 => rooms.first().map_or(0.0, |room| room[0] + room[1]),
        many => gaps.iter().sum::<f32>() / many as f32,
    };
    let even = gaps.iter().all(|own| (own - gap).abs() < 0.5);
    if line_of.len() > MOST_PARAGRAPHS {
        return (list, gap, Vec::new());
    }
    let mut before = None;
    let paragraphs = line_of.iter().map(|at| {
        let continued = before.replace(*at) == Some(*at);
        let Laid { level, size, least, .. } = &laid[*at];
        let own_list = laid[*at].list();
        let within = |emu: Option<f64>| g.units(emu.unwrap_or(0.0));
        let indent = within(level.margin).clamp(0.0, LONGEST);
        // (The first row starts in the box.)
        let hang = (-within(level.first_row)).clamp(-LONGEST, indent);
        let own_height = match level.line {
            Some((true, share)) => share * SINGLE,
            Some((false, points)) => points / (size * scale).max(1.0),
            None => SINGLE,
        };
        let own_height = (own_height as f32).clamp(0.5, 4.0);
        let own_align = level.align.unwrap_or(Align::Left);
        let (marker_color, marker_size) = laid[*at].sign_look();
        ParagraphStyle {
            align: (own_align != align).then_some(own_align),
            list: (own_list != list).then_some(own_list),
            marker: match own_list {
                ListStyle::Bullets => {
                    level.sign.as_deref().and_then(|sign| sign_shown(sign, level.sign_font.as_deref()))
                }
                ListStyle::Numbers => level.count.0.map(str::to_owned),
                ListStyle::None => None,
            },
            marker_picture: level.sign_picture.clone().filter(|_| own_list == ListStyle::Bullets),
            marker_color,
            marker_size,
            start: Some(level.count.1).filter(|start| own_list == ListStyle::Numbers && *start > 1),
            indent: (indent >= 0.5).then_some(indent),
            hang: (hang.abs() >= 0.5).then_some(hang),
            before: (!even).then_some(rooms[*at][0]),
            after: (!even).then_some(rooms[*at][1]),
            // (Where no line has a look of its own, each is at least as high as the box's letters: a line
            // with smaller ones, or an empty one, says how high it is to be lower.)
            line_height: ((own_height - line_height).abs() > 0.005 || letters - least * scale > 0.05)
                .then_some(own_height),
            anew: false,
            continued,
        }
    });
    let mut paragraphs: Vec<ParagraphStyle> = paragraphs.collect();
    // There, a paragraph's number goes by how deep it is; here, by how far in. Where that comes to
    // another number, the line says its own.
    let mut there: Vec<Option<(u32, Count)>> = Vec::new();
    let mut here = Counter::default();
    for (own, at) in paragraphs.iter_mut().zip(line_of) {
        let Laid { level, depth, worded, begins_empty, .. } = &laid[*at];
        if own.continued || !worded {
            continue;
        }
        there.truncate(depth + 1);
        there.resize(depth + 1, None);
        let kind = own.list.unwrap_or(list);
        there[*depth] = (kind == ListStyle::Numbers).then(|| match there[*depth] {
            Some((number, count)) if count == level.count => (number.saturating_add(1), count),
            _ => (level.count.1, level.count),
        });
        if *begins_empty {
            continue;
        }
        let before = here.clone();
        let number = here.next(own, kind);
        if let Some((wanted, _)) = there[*depth].filter(|(wanted, _)| Some(*wanted) != number) {
            own.start = Some(wanted);
            here = before.clone();
            // (The first number of the list it would go on with says nothing new.)
            if here.next(own, kind) != Some(wanted) {
                (own.anew, here) = (true, before);
                here.next(own, kind);
            }
        }
    }
    let alike = paragraphs.iter().all(|own| *own == ParagraphStyle::default());
    if alike {
        return (list, gap, Vec::new());
    }
    // A mark with no room of its own stands right before the words, and further rows under it.
    for own in &mut paragraphs {
        if own.list.unwrap_or(list) != ListStyle::None {
            own.hang = own.hang.or(Some(0.0));
        }
    }
    (list, gap, paragraphs)
}

/// How a list is counted: the way its numbers are written, and the first of them.
pub(super) type Count = (Option<&'static str>, u32);

/// Words, the looks of runs in them and those of their lines.
pub(super) type Worded = (String, Vec<sp_model::TextSpan>, Vec<ParagraphStyle>);

/// How many empty lines a text object has above its words.
pub(super) fn empty_above(object: &Object) -> usize {
    object.as_text().map_or(0, |text| text.split('\n').take_while(|line| line.trim().is_empty()).count())
}

/// The words without the empty lines above and below them. `None` when there are none.
pub(super) fn without_lines_around(
    text: &str,
    spans: &[sp_model::TextSpan],
    paragraphs: &[ParagraphStyle],
) -> Option<Worded> {
    let above: usize =
        text.split_inclusive('\n').take_while(|line| line.trim().is_empty()).map(|line| line.chars().count()).sum();
    let last = text.trim_end().len();
    let end = text[last..].find('\n').map_or(text.len(), |at| last + at);
    let kept: String = text[..end].chars().skip(above).collect();
    let long = kept.chars().count();
    if long == 0 || kept.len() == text.len() {
        return None;
    }
    let within = |at: usize| at.saturating_sub(above).min(long);
    let spans = spans
        .iter()
        .map(|span| sp_model::TextSpan::new(within(span.start), within(span.end), span.style.clone()))
        .filter(|span| span.start < span.end)
        .collect();
    let first = text.chars().take(above).filter(|c| *c == '\n').count();
    let mut paragraphs: Vec<ParagraphStyle> =
        paragraphs.iter().skip(first).take(kept.matches('\n').count() + 1).cloned().collect();
    if let Some(own) = paragraphs.first_mut() {
        own.continued = false;
    }
    Some((kept, spans, paragraphs))
}
