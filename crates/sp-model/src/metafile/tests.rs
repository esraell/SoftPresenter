//! Files made up here, record by record; none is anybody's.

use super::canvas::MOST_POINTS;
use super::*;

fn go() -> bool {
    false
}

fn read_all(bytes: &[u8]) -> Result<Drawing, Refused> {
    read(bytes, &go).unwrap()
}

/// Two dots across and two down, lowest row first: red and green above, blue and white below. Each
/// row has two bytes to fill it up.
fn four_dots(high: i32) -> Vec<u8> {
    let rows = [[255, 0, 0, 255, 255, 255, 0, 0], [0, 0, 255, 0, 255, 0, 0, 0]].concat();
    dib([2, high], 24, 0, &[], &rows)
}

fn dib(size: [i32; 2], bits: u16, packing: u32, colours: &[[u8; 4]], rows: &[u8]) -> Vec<u8> {
    let mut made = 40_u32.to_le_bytes().to_vec();
    size.iter().for_each(|side| made.extend(side.to_le_bytes()));
    made.extend(1_u16.to_le_bytes());
    made.extend(bits.to_le_bytes());
    for word in [packing, 0, 0, 0, colours.len() as u32, 0] {
        made.extend(word.to_le_bytes());
    }
    made.extend(colours.concat());
    made.extend(rows);
    made
}

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255; 4];

fn wmf(records: &[(u16, Vec<u8>)]) -> Vec<u8> {
    let mut made: Vec<u8> = [1_u16, 9, 0x0300, 0, 0, 0, 0, 0, 0].iter().flat_map(|word| word.to_le_bytes()).collect();
    for (kind, inside) in records {
        made.extend((inside.len() as u32 / 2 + 3).to_le_bytes());
        made.extend(kind.to_le_bytes());
        made.extend(inside);
    }
    made
}

/// The same after the head with a box, 0 to 100 across and 0 to 50 down.
fn placed(records: &[(u16, Vec<u8>)]) -> Vec<u8> {
    let mut made = 0x9AC6_CDD7_u32.to_le_bytes().to_vec();
    made.extend([0_u16, 0, 0, 100, 50, 96, 0, 0, 0].iter().flat_map(|word| word.to_le_bytes()));
    [made, wmf(records)].concat()
}

fn words(all: &[i16]) -> Vec<u8> {
    all.iter().flat_map(|word| word.to_le_bytes()).collect()
}

/// StretchDIB of a bitmap two by two; `to` is across, down, and how far.
fn stretch(mixing: u32, to: [i16; 4], picture: &[u8]) -> (u16, Vec<u8>) {
    let [x, y, across, down] = to;
    let numbers = words(&[0, 2, 2, 0, 0, down, across, y, x]);
    (0x0F43, [&mixing.to_le_bytes()[..], &numbers, picture].concat())
}

const END: (u16, Vec<u8>) = (0, Vec::new());

fn chosen(which: i16) -> (u16, Vec<u8>) {
    (0x012D, words(&[which]))
}

fn pen(style: i16, width: i16, colour: u32) -> (u16, Vec<u8>) {
    (0x02FA, [&words(&[style, width, 0])[..], &colour.to_le_bytes()].concat())
}

fn brush(style: i16, colour: u32) -> (u16, Vec<u8>) {
    (0x02FC, [&words(&[style])[..], &colour.to_le_bytes(), &[0, 0]].concat())
}

fn font(height: i16, turned: i16, charset: u8, face: &str) -> (u16, Vec<u8>) {
    let looks = [0, 0, 0, charset, 0, 0, 0, 0];
    let name = [face.as_bytes(), &[0; 32][face.len()..]].concat();
    (0x02FB, [&words(&[height, 0, turned, 0, 700])[..], &looks, &name].concat())
}

/// ExtTextOut: where (across, down), what is wanted of the box, the box, the words and their steps.
fn in_a_box(at: [i16; 2], wanted: i16, over: [i16; 4], said: &[u8], steps: &[i16]) -> (u16, Vec<u8>) {
    let mut made = words(&[at[1], at[0], said.len() as i16, wanted]);
    if wanted & 6 != 0 {
        made.extend(words(&over));
    }
    made.extend(said);
    made.resize(made.len().next_multiple_of(2), 0);
    made.extend(words(steps));
    (0x0A32, made)
}

fn steps_of(records: Vec<(u16, Vec<u8>)>) -> Vec<Step> {
    read_all(&placed(&[records, vec![END]].concat())).unwrap().steps
}

fn refused(records: Vec<(u16, Vec<u8>)>) -> Why {
    read_all(&placed(&[records, vec![END]].concat())).unwrap_err().why
}

fn window(across: i16, down: i16) -> Vec<(u16, Vec<u8>)> {
    vec![(0x0103, words(&[8])), (0x020B, words(&[0, 0])), (0x020C, words(&[down, across]))]
}

fn emf(records: &[(u32, Vec<u8>)]) -> Vec<u8> {
    // A frame of 100 by 50 dots, on a screen with ten dots a millimetre.
    let head: [i32; 25] =
        [1, 108, 0, 0, 99, 49, 0, 0, 1000, 500, 0x464D_4520, 0x10000, 0, 0, 1, 0, 0, 0, 1000, 1000, 100, 100, 0, 0, 0];
    let mut made: Vec<u8> = head.iter().flat_map(|word| word.to_le_bytes()).collect();
    made.resize(108, 0);
    for (kind, inside) in records {
        made.extend(kind.to_le_bytes());
        made.extend((inside.len() as u32 + 8).to_le_bytes());
        made.extend(inside);
    }
    made
}

fn longs(all: &[i32]) -> Vec<u8> {
    all.iter().flat_map(|word| word.to_le_bytes()).collect()
}

/// StretchDIBits of a bitmap two by two of 24 bits.
fn stretch_bits(mixing: u32, to: [i32; 4], picture: &[u8]) -> (u32, Vec<u8>) {
    let [x, y, across, down] = to;
    let rows = picture.len() as i32 - 40;
    let numbers = longs(&[0, 0, 99, 49, x, y, 0, 0, 2, 2, 80, 40, 120, rows, 0, mixing.cast_signed(), across, down]);
    (81, [&numbers[..], picture].concat())
}

const EOF: (u32, Vec<u8>) = (14, Vec::new());

fn dots_of(drawing: &Drawing) -> Vec<[u8; 4]> {
    drawing.one_bitmap().unwrap().dots.as_chunks::<4>().0.to_vec()
}

#[test]
fn a_wmf_that_is_one_bitmap_is_that_bitmap() {
    let upright = [RED, GREEN, BLUE, WHITE];
    let of = |mut records: Vec<_>, to, high| {
        records.extend([stretch(COPY, to, &four_dots(high)), END]);
        dots_of(&read_all(&wmf(&records)).unwrap())
    };
    assert_eq!(of(window(100, 50), [0, 0, 100, 50], 2), upright);
    // Rows from the top; and a box that runs to the left, or up.
    assert_eq!(of(window(100, 50), [0, 0, 100, 50], -2), [BLUE, WHITE, RED, GREEN]);
    assert_eq!(of(window(100, 50), [100, 0, -100, 50], 2), [GREEN, RED, WHITE, BLUE]);
    assert_eq!(of(window(100, 50), [0, 50, 100, -50], 2), [BLUE, WHITE, RED, GREEN]);
    // The box in the head stands for a window.
    let made = placed(&[stretch(COPY, [0, 0, 100, 50], &four_dots(2)), END]);
    assert_eq!(dots_of(&read_all(&made).unwrap()), upright);
    // One that fills half the frame is a step of a drawing, and no picture by itself.
    let half = read_all(&placed(&[stretch(COPY, [0, 0, 50, 50], &four_dots(2)), END])).unwrap();
    assert!(half.one_bitmap().is_none());
    let [Step::Bitmap { at, .. }] = &half.steps[..] else { panic!("{half:?}") };
    assert_eq!(*at, [0.0, 0.0, 0.5, 1.0]);
    // One that asks for twice as many dots across as there are fills half its box; for fewer, it isn't drawn.
    let asks = |wide: i16| {
        let mut record = stretch(COPY, [0, 0, 100, 50], &four_dots(2));
        record.1[8..10].copy_from_slice(&wide.to_le_bytes());
        read_all(&placed(&[record, END]))
    };
    let half = asks(4).unwrap();
    assert!(matches!(&half.steps[..], [Step::Bitmap { at: [0.0, 0.0, 0.5, 1.0], .. }]), "{half:?}");
    assert_eq!(asks(1).unwrap_err().why, Why::NotDrawn);
}

#[test]
fn an_emf_that_is_one_bitmap_is_that_bitmap() {
    let upright = [RED, GREEN, BLUE, WHITE];
    let plain = emf(&[stretch_bits(COPY, [0, 0, 100, 50], &four_dots(2)), EOF]);
    assert_eq!(dots_of(&read_all(&plain).unwrap()), upright);
    // Through a window whose numbers run up, and back from a state that was saved.
    let through = |mode: i32, window: [i32; 2], view: [i32; 2], from: [i32; 2], to| {
        let set = [
            (33, vec![]),
            (17, longs(&[mode])),
            (9, longs(&window)),
            (11, longs(&view)),
            (12, longs(&from)),
            stretch_bits(COPY, to, &four_dots(2)),
            (34, longs(&[-1])),
            EOF,
        ];
        dots_of(&read_all(&emf(&set)).unwrap())
    };
    assert_eq!(through(8, [200, 100], [100, 50], [0, 0], [0, 0, 200, 100]), upright);
    assert_eq!(through(8, [200, -100], [100, 50], [0, 0], [0, 0, 200, -100]), upright);
    assert_eq!(through(8, [200, -100], [100, 50], [0, 50], [0, 0, 200, 100]), [BLUE, WHITE, RED, GREEN]);
    assert_eq!(through(7, [200, 100], [100, 5000], [0, 0], [0, 0, 200, 100]), upright, "both sides alike");
}

#[test]
fn bitmaps_of_few_and_of_many_colours_are_read() {
    let colours = [[255, 0, 0, 0], [0, 0, 255, 0]];
    let of = |bits, colours: &[[u8; 4]], rows: &[u8]| {
        let made = placed(&[stretch(COPY, [0, 0, 100, 50], &dib([2, 2], bits, 0, colours, rows)), END]);
        read_all(&made).map(|drawing| dots_of(&drawing))
    };
    let wanted = Ok(vec![RED, BLUE, BLUE, RED]);
    assert_eq!(of(1, &colours, &[0b0100_0000, 0, 0, 0, 0b1000_0000, 0, 0, 0]), wanted);
    assert_eq!(of(4, &colours, &[0x01, 0, 0, 0, 0x10, 0, 0, 0]), wanted);
    assert_eq!(of(8, &colours, &[0, 1, 0, 0, 1, 0, 0, 0]), wanted);
    assert_eq!(of(16, &[], &[0x1F, 0, 0, 0x7C, 0, 0x7C, 0x1F, 0]), wanted);
    assert_eq!(of(32, &[], &[255, 0, 0, 0, 0, 0, 255, 9, 0, 0, 255, 0, 255, 0, 0, 0]), wanted);
}

#[test]
fn what_cant_be_drawn_refuses_the_whole_and_says_why() {
    let bitmap = || stretch(COPY, [0, 0, 100, 50], &four_dots(2));
    let of = |record: (u16, Vec<u8>)| {
        let refused = read_all(&placed(&[bitmap(), record, END])).unwrap_err();
        assert_eq!(refused.format, Format::Wmf);
        (refused.record, refused.why)
    };
    // A flood of colour, a kind nobody knows, a hole in what is drawn on, a layout from the right.
    for kind in [0x0548, 0x7777, 0x0415, 0x0149] {
        assert_eq!(of((kind, words(&[1, 1, 1, 1]))), (Some(kind.into()), Why::NotDrawn));
    }
    assert_eq!(of(stretch(0x0088_00C6, [0, 0, 100, 50], &four_dots(2))).1, Why::Mixing(0x0088_00C6));
    let packed = dib([2, 2], 8, 1, &[[0; 4]], &[0; 8]);
    assert_eq!(of(stretch(COPY, [0, 0, 100, 50], &packed)).1, Why::Bits { bits: 8, packing: 1 });
    let nothing = read_all(&placed(&[(0x0102, words(&[1])), END])).unwrap_err();
    assert_eq!((nothing.record, nothing.why), (None, Why::Empty));
    assert_eq!(nothing.to_string(), "Wmf: Empty");

    let bits = || stretch_bits(COPY, [0, 0, 100, 50], &four_dots(2));
    let of = |record: (u32, Vec<u8>)| read_all(&emf(&[bits(), record, EOF])).map_err(|refused| refused.why);
    // A region filled, an ArcTo; a cut that leaves a box out; one that says it has boxes, without them.
    assert_eq!(of((71, longs(&[0, 0, 9, 9]))), Err(Why::NotDrawn));
    assert_eq!(of((55, longs(&[0; 8]))), Err(Why::NotDrawn));
    assert_eq!(of((75, longs(&[32, 4]))), Err(Why::NotDrawn));
    assert_eq!(of((75, longs(&[0, 5]))).map(|drawing| drawing.steps.len()), Ok(1));
    assert_eq!(of((75, longs(&[32, 1]))), Err(Why::Damaged));
    // The newer kind of drawing beside the plain one, and alone.
    let plus = |flags: i32| (70, longs(&[16, 0x2B46_4D45, 0x4001 | flags << 16, 12]));
    assert_eq!(of(plus(1)).map(|drawing| drawing.steps.len()), Ok(1));
    assert_eq!(of(plus(0)), Err(Why::NotDrawn));

    assert!(read(b"\x89PNG\r\n\x1a\n and more of it, long enough for a head", &go).is_none());
    assert!(read(b"", &go).is_none());
}

#[test]
fn a_file_that_asks_for_too_much_is_refused_before_it_gets_it() {
    // A bitmap of two thousand million dots with eight bytes of them.
    let vast = dib([i32::from(i16::MAX), i32::from(i16::MAX)], 1, 0, &[[0; 4]; 2], &[0; 8]);
    let mut asks = stretch(COPY, [0, 0, 100, 50], &vast);
    asks.1[6..10].copy_from_slice(&words(&[i16::MAX, i16::MAX]));
    assert_eq!(read_all(&placed(&[asks, END])).unwrap_err().why, Why::TooMuch);
    let many = vec![(0x0102, words(&[1])); MOST_RECORDS + 1];
    assert_eq!(read_all(&placed(&many)).unwrap_err().why, Why::TooMuch);
    // Lines from side to side, boxes over all of it, and a cut for each step.
    let across = |many: usize| {
        let points: Vec<i16> = (0..many).flat_map(|at| [at as i16 % 2 * 100, 9]).collect();
        (0x0325, words(&[&[many as i16][..], &points].concat()))
    };
    assert_eq!(read_all(&placed(&[across(9_000), END])).unwrap().steps.len(), 1);
    assert_eq!(read_all(&placed(&[across(9_000), across(9_000), END])).unwrap_err().why, Why::TooMuch);
    let all = (0x041B, words(&[50, 100, 0, 0]));
    assert!(read_all(&placed(&[vec![all.clone(); 600], vec![END]].concat())).is_ok());
    assert_eq!(read_all(&placed(&[vec![all.clone(); 1_100], vec![END]].concat())).unwrap_err().why, Why::TooMuch);
    let small = (0x041B, words(&[1, 1, 0, 0]));
    let cut = (0x0416, words(&[50, 100, 0, 0]));
    assert!(read_all(&placed(&[vec![small.clone(); 1_100], vec![END]].concat())).is_ok());
    let each = vec![vec![(0x001E, vec![]), cut, small, (0x0127, words(&[-1]))]; 1_100].concat();
    assert_eq!(read_all(&placed(&[each, vec![END]].concat())).unwrap_err().why, Why::TooMuch);
    // A line of many corners, so wide that each is rounded with many places of its own.
    let zigzag: Vec<[i16; 2]> = (0..16_000).map(|at| [at % 2, 9]).collect();
    let zigzag = |width: i32| {
        let pen = (38, longs(&[1, 0, width, 0, 0]));
        emf_steps(&[vec![pen, (37, longs(&[1]))], vec![(87, shorts(&zigzag)); 8]].concat()).map(|steps| steps.len())
    };
    assert_eq!((zigzag(1), zigzag(1_000)), (Ok(8), Err(Why::TooMuch)));
    // A line far out of the frame: whole it is nothing, but dashes are made all along it.
    let far = |style: i16| {
        let line = [(0x0214, words(&[0, i16::MIN])), (0x0213, words(&[0, i16::MAX])), END];
        read_all(&wmf(&[window(1, 1), vec![pen(style, 0, 0), chosen(0)], line.to_vec()].concat()))
    };
    assert!(far(0).is_ok());
    assert_eq!(far(2).unwrap_err().why, Why::TooMuch);
    // A pen far wider than the frame, and many corners of one that is only wide.
    let wide = |width: i16, many: usize| {
        let points: Vec<i16> = (0..many).flat_map(|at| [at as i16 % 2, 0]).collect();
        let line = [(0x0325, words(&[&[many as i16][..], &points].concat())), END];
        read_all(&placed(&[vec![pen(0, width, 0), chosen(0)], line.to_vec()].concat()))
    };
    assert!(wide(1_000, 2).is_ok());
    assert_eq!(wide(1_001, 2).unwrap_err().why, Why::Damaged);
    assert_eq!(wide(i16::MAX, 2).unwrap_err().why, Why::Damaged);
    assert!(wide(5, 32_000).is_ok());
    assert_eq!(wide(1_000, 32_000).unwrap_err().why, Why::TooMuch);
    // Many polygons in one record, with more places together than any picture has.
    let each = 30_000_i16;
    let many = MOST_POINTS / each as usize + 1;
    let counts = [vec![many as i16], vec![each; many], vec![0; many * each as usize * 2]].concat();
    assert_eq!(read_all(&placed(&[(0x0538, words(&counts)), END])).unwrap_err().why, Why::TooMuch);
    let saved = vec![(0x001E, vec![]); MOST_SAVED + 1];
    assert_eq!(read_all(&placed(&saved)).unwrap_err().why, Why::TooMuch);
    let good = placed(&[stretch(COPY, [0, 0, 100, 50], &four_dots(2)), END]);
    assert_eq!(read(&good, &|| true).unwrap().unwrap_err().why, Why::Stopped);
}

#[test]
fn forms_and_lines_are_drawn_with_what_is_chosen() {
    let square = |to: [f64; 2]| {
        vec![Go::To([0.0, 0.0]), Go::Line([to[0], 0.0]), Go::Line(to), Go::Line([0.0, to[1]]), Go::Close]
    };
    let steps = steps_of(vec![
        pen(0, 5, 0x00_00FF),
        brush(0, 0xFF_0000),
        chosen(0),
        chosen(1),
        (0x0106, words(&[2])),
        (0x041B, words(&[25, 50, 0, 0])),
        // No line; then no fill either, which draws nothing.
        pen(5, 0, 0),
        chosen(2),
        (0x041B, words(&[50, 100, 0, 0])),
        brush(1, 0),
        chosen(3),
        (0x041B, words(&[50, 100, 0, 0])),
        // The number of one that is gone is the next one's.
        (0x01F0, words(&[0])),
        pen(1, 1, 0),
        chosen(0),
        (0x0214, words(&[0, 0])),
        (0x0213, words(&[50, 100])),
        (0x0213, words(&[0, 100])),
    ]);
    let line = Line { colour: [255, 0, 0], width: 0.05, dashes: vec![], ends: Ends::Round, corners: Corners::Round };
    let fill = Some(Fill { colour: [0, 0, 255], winding: true });
    let dashed =
        Line { colour: [0; 3], width: 0.01, dashes: vec![3.0, 1.0], ends: Ends::Flat, corners: Corners::Round };
    let gaps = Line { colour: [255; 3], dashes: vec![], ..dashed.clone() };
    let on = |path: Vec<Go>| {
        [&gaps, &dashed].map(|line| Step::Form { path: path.clone(), fill: None, line: Some(line.clone()), cut: None })
    };
    let ([gaps_one, one], [gaps_two, two]) =
        (on(vec![Go::To([0.0, 0.0]), Go::Line([1.0, 1.0])]), on(vec![Go::To([1.0, 1.0]), Go::Line([1.0, 0.0])]));
    let wanted = [
        Step::Form { path: square([0.5, 0.5]), fill, line: Some(line), cut: None },
        Step::Form { path: square([1.0, 1.0]), fill, line: None, cut: None },
        gaps_one,
        one,
        gaps_two,
        two,
    ];
    assert_eq!(steps, wanted);
    // With nothing behind words there is nothing in the gaps either.
    let clear =
        vec![(0x0102, words(&[1])), pen(1, 1, 0), chosen(0), (0x0214, words(&[0, 0])), (0x0213, words(&[50, 100]))];
    assert_eq!(steps_of(clear).len(), 1);
    // Filled with a pattern, or mixed with what is there.
    let shape = || (0x041B, words(&[50, 100, 0, 0]));
    assert_eq!(refused(vec![brush(2, 0), chosen(0), shape()]), Why::NotDrawn);
    assert_eq!(refused(vec![(0x0104, words(&[7])), shape()]), Why::Mixing(7));
    assert_eq!(refused(vec![chosen(9)]), Why::Damaged);
}

#[test]
fn an_arc_goes_against_the_clock_from_its_start_to_its_end() {
    let arc = |window: [i16; 2], ends: [i16; 4], over: [i16; 4]| {
        let of = |[x0, y0, x1, y1]: [i16; 4]| [y1, x1, y0, x0];
        let all = [of(ends), of(over)].concat();
        let steps = steps_of(vec![(0x020C, words(&[window[1], window[0]])), (0x0817, words(&all))]);
        let [Step::Form { path, fill: None, .. }] = &steps[..] else { panic!("{steps:?}") };
        path.clone()
    };
    let near = |go: &Go, to: [f64; 2]| {
        let is = *go.points().last().unwrap();
        assert!(is.iter().zip(to).all(|(is, to)| (is - to).abs() < 1e-9), "{is:?} {to:?}");
    };
    // From the right to the top is a quarter; from the top to the right, three.
    let path = arc([100, 50], [100, 25, 50, 0], [0, 0, 100, 50]);
    assert_eq!(path.len(), 2, "{path:?}");
    near(&path[0], [1.0, 0.5]);
    near(&path[1], [0.5, 0.0]);
    let path = arc([100, 50], [50, 0, 100, 25], [0, 0, 100, 50]);
    assert_eq!(path.len(), 4, "{path:?}");
    near(&path[1], [0.0, 0.5]);
    // In a window whose numbers run up, still against the clock as it is seen.
    let path = arc([100, -50], [100, -25, 50, 0], [0, 0, 100, -50]);
    assert_eq!(path.len(), 2, "{path:?}");
    near(&path[1], [0.5, 0.0]);
}

#[test]
fn words_have_their_letters_place_and_look() {
    let one = |records| {
        let steps = steps_of(records);
        let [Step::Words(words)] = &steps[..] else { panic!("{steps:?}") };
        words.clone()
    };
    let said = |bytes: &[u8]| {
        let mut made = [words(&[bytes.len() as i16]), bytes.to_vec()].concat();
        made.resize(made.len().next_multiple_of(2), 0);
        (0x0521, [made, words(&[25, 10])].concat())
    };
    let made = one(vec![font(-10, 900, 0, "Arial"), chosen(0), (0x0209, words(&[0xFF, 0])), said(b"Caf\xe9")]);
    assert_eq!((&made.words[..], &made.face[..], made.weight, made.colour), ("Café", "Arial", 700, [255, 0, 0]));
    assert_eq!((made.at, made.high, made.steps), ([0.1, 0.5], High::Letters(0.2), None));
    assert_eq!((made.across, made.down, made.behind), (Across::Left, Down::Top, Some([255; 3])));
    assert!((made.turned + std::f64::consts::FRAC_PI_2).abs() < 1e-9, "a quarter against the clock");
    let made = one(vec![
        font(10, 0, 204, "Arial"),
        chosen(0),
        (0x012E, words(&[24 | 6])),
        (0x0102, words(&[1])),
        in_a_box([50, 25], 0, [0; 4], b"\xd1\xe2\xe5\xf2", &[10, 10, 10, 10]),
    ]);
    assert_eq!((&made.words[..], made.high, made.behind), ("Свет", High::Line(0.2), None));
    assert_eq!((made.across, made.down, made.steps), (Across::Middle, Down::Baseline, Some(vec![0.1; 4])));
    for charset in [2, 1] {
        assert_eq!(one(vec![font(10, 0, charset, "Symbol"), chosen(0), said(b"DW\xb3")]).words, "ΔΩ≥");
    }
    // A typeface of pictures or signs, whatever it says of its letters; one with a like name has letters.
    for (charset, face) in
        [(0, "Wingdings"), (1, "Wingdings 2"), (1, "Webdings"), (0, "ITC Zapf Dingbats"), (0, "Symbol")]
    {
        let why = refused(vec![font(10, 0, charset, face), chosen(0), said(b"JK")]);
        assert_eq!(why, Why::Letters, "{face}, {charset}");
    }
    assert_eq!(one(vec![font(10, 0, 0, "Zapf Chancery"), chosen(0), said(b"JK")]).words, "JK");
    // Pictures for letters, letters of another script, letters from the right, more room between them.
    assert_eq!(refused(vec![font(10, 0, 2, "Wingdings"), chosen(0), said(b"a")]), Why::Letters);
    assert_eq!(refused(vec![font(10, 0, 128, "Arial"), chosen(0), said(b"\x82\xa0")]), Why::Letters);
    assert_eq!(refused(vec![font(10, 0, 1, "Arial"), chosen(0), said(b"\xd0\xc2")]), Why::Letters);
    assert_eq!(refused(vec![(0x012E, words(&[256])), said(b"a")]), Why::Letters);
    assert_eq!(refused(vec![(0x0108, words(&[3])), said(b"a")]), Why::NotDrawn);
    // From the pen, which goes on as far as the words say; where they don't, it isn't known.
    let from_the_pen = |steps: &[i16]| {
        let start = [font(10, 0, 0, "Arial"), chosen(0), (0x012E, words(&[1])), (0x0214, words(&[0, 20]))];
        [&start[..], &[in_a_box([0, 0], 0, [0; 4], b"ab", steps), said(b"c")]].concat()
    };
    assert_eq!(refused(from_the_pen(&[])), Why::Letters);
    let mut turned = from_the_pen(&[5, 5]);
    turned[0] = font(10, 900, 0, "Arial");
    assert_eq!(refused(turned.clone()), Why::Letters, "the pen goes up");
    // The last words may leave it anywhere; a line from there can't be drawn.
    for mut last in [turned, from_the_pen(&[])] {
        last.pop();
        assert_eq!(one(last.clone()).words, "ab");
        assert!(steps_of([&last[..], &[(0x0214, words(&[0, 0])), (0x0213, words(&[9, 9]))]].concat()).len() == 2);
        last.push((0x0213, words(&[9, 9])));
        assert_eq!(refused(last), Why::Damaged);
    }
    // In the screen's own typeface, which it is until one is chosen; no words need none, and no window.
    assert_eq!(refused(vec![said(b"a")]), Why::Letters);
    let square = (0x041B, words(&[25, 50, 0, 0]));
    // Of blanks what is behind them shows, and a line under them; without either nothing does, in any typeface.
    let clear = (0x0102, words(&[1]));
    assert_eq!(steps_of(vec![clear.clone(), said(b"  "), square.clone()]).len(), 1);
    assert_eq!(refused(vec![said(b"  "), square.clone()]), Why::Letters, "as large as nobody can tell");
    let blanks = one(vec![font(10, 0, 0, "Arial"), chosen(0), said(b"  ")]);
    assert_eq!((&blanks.words[..], blanks.behind), ("  ", Some([255; 3])));
    let mut underlined = font(10, 0, 0, "Arial");
    underlined.1[11] = 1;
    assert_eq!(one(vec![underlined, chosen(0), clear, said(b"  ")]).words, "  ");
    // Letters of another width than the typeface's: their steps say how far they go, but none are made wider.
    let of_width = |width: i16, steps: &[i16]| {
        let mut font = font(10, 0, 0, "Arial");
        font.1[2..4].copy_from_slice(&words(&[width]));
        read_all(&placed(&[font, chosen(0), in_a_box([0, 0], 0, [0; 4], b"ab", steps), END])).map(|_| ())
    };
    let of_width = |width, steps: &[i16]| of_width(width, steps).map_err(|refused| refused.why);
    assert_eq!([of_width(4, &[5, 5]), of_width(4, &[]), of_width(0, &[])], [Ok(()), Err(Why::Letters), Ok(())]);
    assert_eq!(of_width(9, &[9, 9]), Err(Why::Letters));
    let none = [vec![said(b"")], window(100, 50), vec![square, END]].concat();
    assert_eq!(read_all(&wmf(&none)).unwrap().steps.len(), 1);
    let steps = from_the_pen(&[5, 5]);
    let made = steps_of([&steps[..5], &[in_a_box([0, 0], 0, [0; 4], b"c", &[5])]].concat());
    let places: Vec<_> =
        made.iter().map(|step| if let Step::Words(words) = step { words.at } else { panic!() }).collect();
    assert_eq!(places, [[0.2, 0.0], [0.3, 0.0]]);
}

#[test]
fn a_box_of_words_is_filled_and_cuts_them_and_a_cut_ends_with_what_was_saved() {
    let steps = steps_of(vec![
        font(10, 0, 0, "Arial"),
        chosen(0),
        in_a_box([0, 0], 2 | 4, [0, 0, 50, 25], b"ab", &[]),
        in_a_box([0, 0], 2, [0, 0, 100, 50], b"", &[]),
    ]);
    let [Step::Form { fill: Some(_), cut: None, .. }, Step::Words(said), Step::Form { cut: None, .. }] = &steps[..]
    else {
        panic!("{steps:?}")
    };
    assert_eq!((said.cut.as_deref(), said.behind), (Some(&vec![[0.0, 0.0, 0.5, 0.5]]), None));
    let shape = || (0x041B, words(&[50, 100, 0, 0]));
    let within = |sides: [i16; 4]| (0x0416, words(&sides));
    let steps = steps_of(vec![
        (0x001E, vec![]),
        within([25, 50, 0, 0]),
        within([50, 100, 0, 25]),
        shape(),
        // Nothing is left to draw on.
        within([50, 100, 25, 50]),
        shape(),
        (0x0127, words(&[-1])),
        shape(),
    ]);
    let cuts: Vec<_> =
        steps.iter().map(|step| if let Step::Form { cut, .. } = step { cut.as_deref() } else { panic!() }).collect();
    assert_eq!(cuts, [Some(&vec![[0.25, 0.0, 0.5, 0.5]]), None]);
}

#[test]
fn a_mask_and_its_picture_are_one_that_shows_what_is_behind() {
    const AND: u32 = 0x0088_00C6;
    const XOR: u32 = 0x0066_0046;
    let two = |rows: [[u8; 4]; 2]| dib([2, 2], 1, 0, &[[0; 4], [255, 255, 255, 0]], &rows.concat());
    // Black where the picture is: its upper left dot and its lower right one.
    let mask = two([[0b1000_0000, 0, 0, 0], [0b0100_0000, 0, 0, 0]]);
    let white = two([[0b0100_0000, 0, 0, 0], [0b1000_0000, 0, 0, 0]]);
    let to = [0, 0, 100, 50];
    let steps = steps_of(vec![stretch(AND, to, &mask), stretch(XOR, to, &white)]);
    let [Step::Bitmap { bitmap, .. }] = &steps[..] else { panic!("{steps:?}") };
    assert_eq!(bitmap.dots.as_chunks::<4>().0, [WHITE, [0; 4], [0; 4], WHITE]);
    // An icon's mask as they are kept, twice as high as the icon: the upper half is meant.
    let long = dib([2, 4], 1, 0, &[[0; 4], [255, 255, 255, 0]], &[&[0; 8][..], &mask[mask.len() - 8..]].concat());
    let part = |mixing: u32, [high, top]: [i16; 2], picture: &[u8]| {
        let numbers = words(&[high, 2, top, 0, 50, 100, 0, 0]);
        (0x0B41, [&mixing.to_le_bytes()[..], &numbers, picture].concat())
    };
    assert_eq!(steps_of(vec![part(AND, [2, 0], &long), part(XOR, [2, 0], &white)]), steps);
    for beyond in [[2, 3], [2, -1], [0, 0], [5, 0]] {
        assert_eq!(refused(vec![part(AND, beyond, &long)]), Why::NotDrawn, "{beyond:?}");
    }
    // Another box, something in between, or a picture where the mask lets through.
    assert_eq!(refused(vec![stretch(AND, to, &mask), stretch(XOR, [0, 0, 50, 50], &white)]), Why::Mixing(XOR));
    let shape = (0x041B, words(&[50, 100, 0, 0]));
    assert_eq!(refused(vec![stretch(AND, to, &mask), shape, stretch(XOR, to, &white)]), Why::Mixing(AND));
    assert_eq!(refused(vec![stretch(AND, to, &mask), stretch(XOR, to, &mask)]), Why::Mixing(XOR));
}

/// Files cut short at every place and with every byte changed: whatever comes of them, nothing ends the
/// app, and what is drawn has the dots it says.
/// The steps of an EMF of these records, whose frame is 100 by 50 dots.
fn emf_steps(records: &[(u32, Vec<u8>)]) -> Result<Vec<Step>, Why> {
    read_all(&emf(&[records, &[EOF]].concat())).map(|drawing| drawing.steps).map_err(|refused| refused.why)
}

/// Six numbers of a world: across, down, and from where.
fn world(all: [f32; 6]) -> Vec<u8> {
    all.iter().flat_map(|part| part.to_le_bytes()).collect()
}

/// Points of an EMF's record, in numbers of two bytes, after its box and their count.
fn shorts(points: &[[i16; 2]]) -> Vec<u8> {
    [longs(&[0, 0, 0, 0, points.len() as i32]), words(points.as_flattened())].concat()
}

/// A brush of this colour, made as number 1 and chosen.
fn emf_brush(colour: i32) -> [(u32, Vec<u8>); 2] {
    [(39, longs(&[1, 0, colour, 0])), (37, longs(&[1]))]
}

const NO_PEN: i32 = 0x8000_0008_u32.cast_signed();

fn emf_font(charset: u8, turned: i32, face: &str) -> Vec<(u32, Vec<u8>)> {
    let mut name: Vec<u8> = face.encode_utf16().flat_map(u16::to_le_bytes).collect();
    name.resize(64, 0);
    let made = [longs(&[2, -10, 0, turned, 0, 700]), vec![1, 0, 0, charset, 0, 0, 0, 0], name].concat();
    vec![(82, made), (37, longs(&[2]))]
}

/// ExtTextOutW. `mode` 2 is for words that go through the window as lines do.
fn emf_words(mode: i32, at: [i32; 2], wanted: i32, over: [i32; 4], said: &str, steps: &[i32]) -> (u32, Vec<u8>) {
    let units: Vec<u16> = said.encode_utf16().collect();
    let mut letters: Vec<u8> = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();
    letters.resize(letters.len().next_multiple_of(4), 0);
    let after = if steps.is_empty() { 0 } else { 76 + letters.len() as i32 };
    let head = [&[0, 0, 0, 0, mode, 0, 0][..], &at, &[units.len() as i32, 76, wanted], &over, &[after]].concat();
    (84, [longs(&head), letters, longs(steps)].concat())
}

#[test]
fn an_emfs_forms_and_lines_go_through_its_window_and_its_world() {
    let square = |[x0, y0, x1, y1]: [f64; 4]| through_all(&[[x0, y0], [x1, y0], [x1, y1], [x0, y1]]);
    let fill = Some(Fill { colour: [255, 0, 0], winding: false });
    let red = |at| Step::Form { path: square(at), fill, line: None, cut: None };
    let start = [&emf_brush(0xFF)[..], &[(37, longs(&[NO_PEN]))]].concat();
    let of = |records: Vec<(u32, Vec<u8>)>| emf_steps(&[start.clone(), records].concat()).unwrap();
    let all = (43, longs(&[0, 0, 10, 10]));
    assert_eq!(of(vec![all.clone()]), [red([0.0, 0.0, 0.1, 0.2])]);
    let window = vec![(17, longs(&[8])), (9, longs(&[20, 20])), (11, longs(&[100, 50]))];
    assert_eq!(of([window, vec![all.clone()]].concat()), [red([0.0, 0.0, 0.5, 0.5])]);
    // Twice as large; 25 on before it (so 50), after it, instead of it, and none any more.
    let world_of = |how: i32, all| (36, [world(all), longs(&[how])].concat());
    let (twice, on) = ([2.0, 0.0, 0.0, 2.0, 0.0, 0.0], [1.0, 0.0, 0.0, 1.0, 25.0, 0.0]);
    let set = (35, world(twice));
    assert_eq!(of(vec![set.clone(), world_of(2, on), all.clone()]), [red([0.5, 0.0, 0.7, 0.4])]);
    assert_eq!(of(vec![set.clone(), world_of(3, on), all.clone()]), [red([0.25, 0.0, 0.45, 0.4])]);
    assert_eq!(of(vec![set.clone(), world_of(4, on), all.clone()]), [red([0.25, 0.0, 0.35, 0.2])]);
    assert_eq!(of(vec![set.clone(), world_of(1, on), all.clone()]), [red([0.0, 0.0, 0.1, 0.2])]);
    // A quarter with the clock, saved and put back.
    let turned = (35, world([0.0, 1.0, -1.0, 0.0, 50.0, 0.0]));
    let line = (87, shorts(&[[0, 0], [10, 0]]));
    let pen = vec![(37, longs(&[0x8000_0007_u32.cast_signed()]))];
    let made = of([pen, vec![(33, vec![]), turned, line.clone(), (34, longs(&[-1])), line]].concat());
    let paths: Vec<_> =
        made.iter().map(|step| if let Step::Form { path, .. } = step { path } else { panic!() }).collect();
    assert_eq!(*paths[0], [Go::To([0.5, 0.0]), Go::Line([0.5, 0.2])]);
    assert_eq!(*paths[1], [Go::To([0.0, 0.0]), Go::Line([0.1, 0.0])]);
    // Polygons, in short numbers and in long ones; curves.
    let two = [longs(&[0, 0, 0, 0, 2, 4, 2, 2]), words(&[0, 0, 10, 0, 0, 10, 10, 10])].concat();
    let [Step::Form { path, .. }] = &of(vec![(91, two)])[..] else { panic!() };
    let first = through_all(&[[0.0, 0.0], [0.1, 0.0]]);
    assert_eq!(*path, [first, through_all(&[[0.0, 0.2], [0.1, 0.2]])].concat());
    let long = (3, longs(&[0, 0, 0, 0, 3, 0, 0, 10, 0, 10, 10]));
    assert_eq!(of(vec![long]), of(vec![(86, shorts(&[[0, 0], [10, 0], [10, 10]]))]));
    assert_eq!(emf_steps(&[(85, shorts(&[[0, 0], [1, 1], [2, 2]]))]), Err(Why::Damaged), "a curve has three more");
}

#[test]
fn an_emfs_line_is_as_wide_as_its_world_makes_it_and_no_wider_than_a_picture() {
    let line = |grown: f32, width: i32, style: i32| {
        let pen = (38, longs(&[1, style, width, 0, 0]));
        let drawn = (87, shorts(&[[0, 0], [10, 0]]));
        let steps = emf_steps(&[(35, world([grown, 0.0, 0.0, grown, 0.0, 0.0])), pen, (37, longs(&[1])), drawn])?;
        let Some(Step::Form { line: Some(line), .. }) = steps.last().cloned() else { panic!("{steps:?}") };
        Ok((steps.len(), line.width, !line.dashes.is_empty()))
    };
    // Dashed as thin as a dot of the screen, however many of the file's own numbers that is.
    assert_eq!(line(1.0, 1, 1), Ok((2, 0.01, true)));
    assert_eq!(line(0.125, 8, 1), Ok((2, 0.01, true)));
    assert_eq!(line(4.0, 1, 1), Ok((1, 0.04, false)));
    assert_eq!(line(1.0, 1_000, 0), Ok((1, 10.0, false)));
    for (grown, width) in [(1.0, 1_001), (1e10, 5_000_000), (1e30, 1)] {
        assert_eq!(line(grown, width, 0), Err(Why::Damaged), "{grown}, {width}");
    }
}

#[test]
fn an_emfs_cut_is_no_further_out_than_what_is_drawn() {
    let grown = (35, world([1e30, 0.0, 0.0, 1e30, 0.0, 0.0]));
    let cut = (30, longs(&[-1, -1, 1, 1]));
    let back = (35, world([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]));
    let all = (43, longs(&[0, 0, 10, 10]));
    let steps = emf_steps(&[grown, cut, back, all]).unwrap();
    let [Step::Form { cut: Some(cut), .. }] = &steps[..] else { panic!("{steps:?}") };
    assert_eq!(**cut, [[-1e6, -1e6, 1e6, 1e6]]);
}

fn through_all(points: &[[f64; 2]]) -> Vec<Go> {
    canvas::through(points.iter().copied(), true)
}

#[test]
fn an_emfs_path_is_put_together_and_drawn_at_once() {
    // A wide pen of its own dashes, flat ends and pointed corners.
    let pen = (95, longs(&[3, 0, 0, 0, 0, 0x1_2207, 5, 0, 0xFF_0000, 0, 2, 10, 5]));
    let start = [&emf_brush(0xFF)[..], &[pen, (37, longs(&[3]))]].concat();
    let made = |last: u32| {
        let path = vec![
            (59, vec![]),
            (27, longs(&[0, 0])),
            (54, longs(&[50, 0])),
            (88, shorts(&[[50, 10], [50, 20], [50, 25]])),
            (61, vec![]),
            (27, longs(&[100, 0])),
            (89, shorts(&[[100, 25], [100, 50]])),
            (60, vec![]),
            (last, longs(&[0; 4])),
        ];
        let mut steps = emf_steps(&[start.clone(), path].concat()).unwrap();
        assert_eq!(steps.len(), 1, "nothing is drawn before");
        let Step::Form { path, fill, line, .. } = steps.remove(0) else { panic!() };
        (path, fill.map(|fill| fill.colour), line)
    };
    let mut wanted = vec![
        Go::To([0.0, 0.0]),
        Go::Line([0.5, 0.0]),
        Go::Curve([[0.5, 0.2], [0.5, 0.4], [0.5, 0.5]]),
        Go::Close,
        Go::To([1.0, 0.0]),
        Go::Line([1.0, 0.5]),
        Go::Line([1.0, 1.0]),
    ];
    let line =
        Line { colour: [0, 0, 255], width: 0.05, dashes: vec![2.0, 1.0], ends: Ends::Flat, corners: Corners::Pointed };
    assert_eq!(made(62), (wanted.clone(), Some([255, 0, 0]), None));
    assert_eq!(made(64), (wanted.clone(), None, Some(line.clone())));
    wanted.push(Go::Close);
    assert_eq!(made(63), (wanted, Some([255, 0, 0]), Some(line)));
    // Corners cut off that ours would leave pointed, said as a whole number or not; with its state it comes back.
    let corner = |limits: Vec<(u32, Vec<u8>)>, style: i32| {
        let pen = (95, longs(&[3, 0, 0, 0, 0, style, 5, 0, 0, 0, 0]));
        let bent = (87, shorts(&[[0, 0], [10, 0], [0, 1]]));
        emf_steps(&[limits, vec![pen, (37, longs(&[3])), bent]].concat()).map(|steps| steps.len())
    };
    let limit = |to: u32| (58, longs(&[to.cast_signed()]));
    let (pointed, round) = (0x1_2000, 0x1_0000);
    assert_eq!(corner(vec![limit(10)], pointed), Ok(1));
    assert_eq!(corner(vec![limit(10.0_f32.to_bits())], pointed), Ok(1));
    assert_eq!(corner(vec![limit(4)], pointed), Err(Why::NotDrawn));
    assert_eq!(corner(vec![limit(4.0_f32.to_bits())], pointed), Err(Why::NotDrawn));
    assert_eq!(corner(vec![limit(4)], round), Ok(1));
    assert_eq!(corner(vec![(33, vec![]), limit(4), (34, longs(&[-1]))], pointed), Ok(1));
    // The ends of dashes are made as corners are, and count so.
    let ends = |style: i32| {
        let pen = (95, longs(&[3, 0, 0, 0, 0, style, 100, 0, 0, 0, 2, 10, 10]));
        let far = shorts(&[[-30_000, 0], [30_000, 0]]);
        emf_steps(&[vec![pen, (37, longs(&[3]))], vec![(87, far); 15]].concat()).map(|steps| steps.len())
    };
    assert_eq!([ends(0x1_0207), ends(0x1_0007)], [Ok(15), Err(Why::TooMuch)]);
    // Dashes of no length: dots, of round ends. With three of them the gap is a dash in its turn.
    let dashes = |long: &[i32]| {
        let head = [3, 0, 0, 0, 0, 0x1_0007, 5, 0, 0, 0, long.len() as i32];
        let line = (87, shorts(&[[0, 0], [10, 0]]));
        emf_steps(&[(95, longs(&[&head[..], long].concat())), (37, longs(&[3])), line]).map(|steps| steps.len())
    };
    assert_eq!([dashes(&[0, 20]), dashes(&[9, 0, 9])], [Err(Why::NotDrawn), Err(Why::NotDrawn)]);
    assert_eq!(dashes(&[20, 0]), Ok(1));
    // None there, one that isn't ended, words in one, one that is saved, a line with a pattern.
    assert_eq!(emf_steps(&[(62, longs(&[0; 4]))]), Err(Why::Damaged));
    assert_eq!(emf_steps(&[(59, vec![]), (62, longs(&[0; 4]))]), Err(Why::Damaged));
    assert_eq!(emf_steps(&[(59, vec![]), emf_words(1, [0, 0], 0, [0; 4], "a", &[])]), Err(Why::NotDrawn));
    assert_eq!(emf_steps(&[(59, vec![]), (33, vec![])]), Err(Why::NotDrawn));
    assert_eq!(emf_steps(&[(95, longs(&[3, 0, 0, 0, 0, 0x1_0000, 5, 2, 0, 0, 0]))]), Err(Why::NotDrawn));
}

#[test]
fn an_emfs_cuts_lie_within_each_other_and_come_back() {
    let region = |how: i32, boxes: &[[i32; 4]]| {
        let head = [32, 1, boxes.len() as i32, boxes.len() as i32 * 16, 0, 0, 0, 0];
        (75, longs(&[&[32 + boxes.len() as i32 * 16, how][..], &head, boxes.as_flattened()].concat()))
    };
    let form = (43, longs(&[0, 0, 100, 50]));
    let none = (75, longs(&[0, 5]));
    let steps = emf_steps(&[
        // A box and one within it; the first kept, so that no cut means that one.
        (30, longs(&[0, 0, 50, 50])),
        (28, vec![]),
        region(5, &[[25, 0, 100, 25], [0, 25, 10, 50]]),
        form.clone(),
        none.clone(),
        form.clone(),
        region(1, &[[0, 0, 10, 10]]),
        form.clone(),
        // Nothing is left.
        region(1, &[[90, 0, 100, 50]]),
        form.clone(),
    ])
    .unwrap();
    let cuts: Vec<_> = steps
        .iter()
        .map(|step| if let Step::Form { cut: Some(cut), .. } = step { cut.to_vec() } else { panic!() })
        .collect();
    let half = vec![[0.0, 0.0, 0.5, 1.0]];
    assert_eq!(cuts, [vec![[0.25, 0.0, 0.5, 0.5], [0.0, 0.5, 0.1, 1.0]], half, vec![[0.0, 0.0, 0.1, 0.2]]]);
    // A box that is turned isn't one.
    let turned = (35, world([0.7, 0.7, -0.7, 0.7, 0.0, 0.0]));
    assert_eq!(emf_steps(&[turned, (30, longs(&[0, 0, 50, 50]))]), Err(Why::NotDrawn));
}

#[test]
fn an_emfs_words_have_their_letters_place_and_turn() {
    let one = |records: Vec<(u32, Vec<u8>)>| {
        emf_steps(&records).map(|steps| {
            let [.., Step::Words(words)] = &steps[..] else { panic!("{steps:?}") };
            words.clone()
        })
    };
    let said = |mode, said: &str, steps: &[i32]| emf_words(mode, [10, 25], 0, [0, 0, -1, -1], said, steps);
    let plain = emf_font(204, 0, "Calibri");
    // (The last is one letter in two pairs of bytes.)
    let made = one([plain.clone(), vec![said(2, "Свет𝄞", &[5, 5, 5, 5, 3, 2])]].concat()).unwrap();
    assert_eq!((&made.words[..], &made.face[..], made.weight, made.italic), ("Свет𝄞", "Calibri", 700, true));
    assert_eq!((made.at, made.high, made.turned), ([0.1, 0.5], High::Letters(0.2), 0.0));
    assert_eq!(made.steps, Some(vec![0.05; 5]));
    // Turned by the world, with the clock, and larger.
    let turned = (35, world([0.0, 2.0, -2.0, 0.0, 0.0, 0.0]));
    let made = one([plain.clone(), vec![turned, said(2, "a", &[5])]].concat()).unwrap();
    assert!((made.turned - std::f64::consts::FRAC_PI_2).abs() < 1e-9, "{}", made.turned);
    assert_eq!((made.at, made.high, made.steps), ([-0.5, 0.4], High::Letters(0.4), Some(vec![0.1])));
    // Filled behind and cut to a box.
    let boxed = emf_words(1, [0, 0], 6, [0, 0, 50, 25], "ab", &[5, 5]);
    let steps = emf_steps(&[plain.clone(), vec![boxed]].concat()).unwrap();
    let [Step::Form { fill: Some(fill), cut: None, .. }, Step::Words(words)] = &steps[..] else { panic!("{steps:?}") };
    assert_eq!((fill.colour, words.behind), ([255; 3], None));
    assert_eq!(words.cut.as_deref(), Some(&vec![[0.0, 0.0, 0.5, 0.5]]));
    // Signs, in both their places; and what can't be told or isn't written so.
    for signs in ["DW", "\u{F044}\u{F057}"] {
        assert_eq!(one([emf_font(2, 0, "Symbol"), vec![said(1, signs, &[])]].concat()).unwrap().words, "ΔΩ");
    }
    let refused = |font: Vec<_>, last: Vec<_>| one([font, last].concat()).unwrap_err();
    assert_eq!(refused(emf_font(2, 0, "Wingdings"), vec![said(1, "J", &[])]), Why::Letters);
    assert_eq!(refused(emf_font(0, 0, "Wingdings"), vec![said(1, "J", &[])]), Why::Letters);
    assert_eq!(refused(plain.clone(), vec![said(1, "\u{F04A}", &[])]), Why::Letters);
    assert_eq!(refused(plain.clone(), vec![emf_words(1, [0, 0], 16, [0; 4], "a", &[])]), Why::Letters);
    assert_eq!(refused(vec![(37, longs(&[0x8000_000D_u32.cast_signed()]))], vec![said(1, "a", &[])]), Why::Letters);
    let mirrored = (35, world([-1.0, 0.0, 0.0, 1.0, 0.0, 0.0]));
    let slanted = (35, world([1.0, 0.0, 0.5, 1.0, 0.0, 0.0]));
    for bent in [mirrored, slanted] {
        assert_eq!(refused(plain.clone(), vec![bent, said(2, "a", &[])]), Why::NotDrawn);
    }
    // A window that runs up mirrors them only where they go through it as lines do.
    let up = vec![(17, longs(&[8])), (9, longs(&[100, -50])), (11, longs(&[100, 50])), (12, longs(&[0, 50]))];
    assert_eq!(one([plain.clone(), up.clone(), vec![said(1, "a", &[])]].concat()).unwrap().at, [0.1, 0.5]);
    assert_eq!(refused(plain, [up, vec![said(2, "a", &[])]].concat()), Why::NotDrawn);
}

#[test]
fn an_emfs_white_mask_and_its_picture_are_one_and_a_box_takes_the_brush() {
    // White where the picture is; and the picture, white where it isn't: red, nothing, blue, nothing.
    let of = |colours: [[u8; 3]; 4]| {
        let [a, b, c, d] = colours;
        dib([2, 2], 24, 0, &[], &[&c[..], &d, &[0; 2], &a, &b, &[0; 2]].concat())
    };
    let (white, black) = ([255; 3], [0; 3]);
    let mask = of([white, black, white, black]);
    let picture = of([[0, 0, 255], white, [255, 0, 0], white]);
    let all = [0, 0, 100, 50];
    let pair = [stretch_bits(0x00EE_0086, all, &mask), stretch_bits(0x0088_00C6, all, &picture)];
    let made = read_all(&emf(&[&pair[..], &[EOF]].concat())).unwrap();
    assert_eq!(dots_of(&made), [RED, [0; 4], BLUE, [0; 4]]);
    assert_eq!(emf_steps(&pair[..1]), Err(Why::Mixing(0x00EE_0086)));
    let other = [pair[0].clone(), stretch_bits(0x0088_00C6, all, &of([black; 4]))];
    assert_eq!(emf_steps(&other), Err(Why::Mixing(0x0088_00C6)));
    // BitBlt without a bitmap: the brush, and the one that leaves all as it is.
    let blt = |mixing: i32| {
        let mut made = longs(&[0, 0, 0, 0, 10, 10, 40, 15, mixing, 0, 0]);
        made.extend(world([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]));
        (76, [made, longs(&[0; 6])].concat())
    };
    let steps = emf_steps(&[&emf_brush(0xFF)[..], &[blt(0x00F0_0021), blt(0x00AA_0029)]].concat()).unwrap();
    let path = through_all(&[[0.1, 0.2], [0.5, 0.2], [0.5, 0.5], [0.1, 0.5]]);
    let fill = Some(Fill { colour: [255, 0, 0], winding: false });
    assert_eq!(steps, [Step::Form { path, fill, line: None, cut: None }]);
}

#[test]
fn a_cut_or_changed_file_is_read_or_refused() {
    let mut wide = window(100, 50);
    wide.extend([(0x001E, vec![]), stretch(COPY, [0, 0, 100, 50], &four_dots(2)), (0x0127, words(&[-1]))]);
    wide.extend([
        pen(0, 2, 0xFF),
        chosen(0),
        font(-10, 0, 0, "Arial"),
        chosen(1),
        (0x0324, words(&[3, 0, 0, 50, 0, 50, 25])),
        (0x0538, words(&[2, 2, 3, 0, 0, 9, 9, 1, 1, 5, 5, 9, 1])),
        (0x0817, words(&[0, 50, 25, 100, 50, 100, 0, 0])),
        (0x061C, words(&[10, 10, 50, 100, 0, 0])),
        (0x0416, words(&[25, 50, 0, 0])),
        (0x0521, [words(&[2]), b"ab".to_vec(), words(&[10, 10])].concat()),
        in_a_box([5, 5], 6, [0, 0, 50, 25], b"abc", &[5, 5, 5]),
        END,
    ]);
    let through = [
        (33, vec![]),
        (17, longs(&[8])),
        (9, longs(&[200, 100])),
        (11, longs(&[100, 50])),
        stretch_bits(COPY, [0, 0, 200, 100], &four_dots(2)),
        (34, longs(&[-1])),
    ];
    let more = [
        &emf_brush(0xFF)[..],
        &emf_font(0, 0, "Arial"),
        &[
            (95, longs(&[3, 0, 0, 0, 0, 0x1_2207, 5, 0, 0xFF_0000, 0, 2, 10, 5])),
            (37, longs(&[3])),
            (35, world([2.0, 0.0, 0.0, 2.0, 0.0, 0.0])),
            (75, longs(&[48, 1, 32, 1, 1, 16, 0, 0, 0, 0, 0, 0, 90, 40])),
            (91, [longs(&[0, 0, 0, 0, 2, 4, 2, 2]), words(&[0, 0, 10, 0, 0, 10, 10, 10])].concat()),
            (45, longs(&[0, 0, 40, 40, 0, 20, 40, 20])),
            (59, vec![]),
            (88, shorts(&[[5, 1], [5, 2], [5, 2]])),
            (60, vec![]),
            (63, longs(&[0; 4])),
            emf_words(2, [5, 5], 6, [0, 0, 50, 25], "abc", &[5, 5, 5]),
            EOF,
        ],
    ]
    .concat();
    let through = [through.to_vec(), more].concat();
    let mut read_whole = 0;
    let mut tried = |bytes: &[u8]| {
        if let Some(Ok(drawing)) = read(bytes, &go) {
            read_whole += 1;
            for step in &drawing.steps {
                match step {
                    Step::Bitmap { at, bitmap, .. } => {
                        assert_eq!(bitmap.dots.len(), bitmap.width as usize * bitmap.height as usize * 4);
                        assert!(at.iter().all(|side| side.is_finite()) && at[0] < at[2] && at[1] < at[3]);
                    }
                    Step::Form { path, line, .. } => {
                        assert!(path.iter().flat_map(Go::points).flatten().all(|side| side.is_finite()));
                        assert!(line.as_ref().is_none_or(|line| (0.0..=10.0).contains(&line.width)));
                    }
                    Step::Words(words) => assert!(words.at.iter().all(|side| side.is_finite())),
                }
            }
        }
    };
    for whole in [wmf(&wide), placed(&wide), emf(&through)] {
        assert!(read_all(&whole).is_ok());
        (0..whole.len()).for_each(|end| tried(&whole[..end]));
        for at in 0..whole.len() {
            for other in [0, 1, 2, 0x7F, 0x80, 0xFE, 0xFF, whole[at] ^ 0x10] {
                let mut changed = whole.clone();
                changed[at] = other;
                tried(&changed);
                // (And the one after it, for numbers of two bytes.)
                if let Some(next) = changed.get_mut(at + 1) {
                    *next = other;
                    tried(&changed);
                }
            }
        }
    }
    assert!(read_whole > 100, "{read_whole}");
}

/// What the files of a folder come to, one line each. (Files of others' are never in this repository.)
#[test]
#[ignore = "reads the folder SP_METAFILES names"]
fn what_a_folder_of_them_comes_to() {
    let mut files: Vec<_> = std::fs::read_dir(std::env::var_os("SP_METAFILES").unwrap()).unwrap().flatten().collect();
    files.sort_by_key(std::fs::DirEntry::file_name);
    for file in files {
        let came = match read(&std::fs::read(file.path()).unwrap(), &go) {
            None => "neither".to_owned(),
            Some(Err(refused)) => refused.to_string(),
            Some(Ok(drawing)) => format!("work {:.1}, {} steps", drawing.work, drawing.steps.len()),
        };
        println!("{}\t{came}", file.file_name().display());
    }
}
