use sp_model::{Object, ObjectKind, OutlinePath, OutlineStep, PathFill, Role, Slide, TextSpan, Theme};

use super::*;

const ROOM: (f32, f32) = (800.0, 400.0);

fn along(paths: &[&[OutlineStep]]) -> Outline {
    let path = |steps: &&[OutlineStep]| OutlinePath { steps: steps.to_vec(), fill: PathFill::None, line: true };
    Outline::new(paths.iter().map(path).collect()).unwrap()
}

/// A line straight across, at this height.
fn level(y: f32) -> [OutlineStep; 2] {
    [OutlineStep::Move([0.0, y]), OutlineStep::Line([1.0, y])]
}

/// The upper half of the box's ellipse, from its left to its right.
fn arch() -> [OutlineStep; 3] {
    let k = 0.276_142;
    [
        OutlineStep::Move([0.0, 0.5]),
        OutlineStep::Curve([0.0, 0.5 - k], [0.5 - k, 0.0], [0.5, 0.0]),
        OutlineStep::Curve([0.5 + k, 0.0], [1.0, 0.5 - k], [1.0, 0.5]),
    ]
}

fn look(align: Align) -> BoxStyle {
    BoxStyle { align, size: 60.0, ..Theme::builtin().templates[0].boxes[0].clone() }
}

fn made(text: &str, style: &BoxStyle, along: &Outline) -> Option<Bent> {
    bend(&mut Fonts::bundled_only(), (text, &[], &[]), style, ROOM, along)
}

fn near(a: f64, b: f64, by: f64) -> bool {
    (a - b).abs() < by
}

/// What a letter reaches, on a baseline at 0.
fn reach_of(letter: &str) -> (Rect, BezPath) {
    let mut fonts = Fonts::bundled_only();
    let layout = super::super::lay_out_within(&mut fonts, letter, &[], &look(Align::Left), 100.0, None);
    let row = rows(&layout, |_| Align::Left).unwrap().remove(0);
    let outline = Affine::translate((0.0, -row.baseline)) * &row.runs[0].letters[0].outline;
    (outline.bounding_box(), outline)
}

/// The outline of a letter is read out of its font right way up, as large as it is set and closed.
#[test]
fn a_letters_outline_is_read_from_its_font() {
    let (reach, outline) = reach_of("L");
    assert!(near(reach.y1, 0.0, 2.0) && reach.y0 < -55.0 && reach.y0 > -85.0, "it stands on the line: {reach:?}");
    assert!(outline.elements().iter().filter(|step| matches!(step, PathEl::ClosePath)).count() == 1);
    // Its foot is wider than its head: it isn't upside down.
    let wide = |y: f64| (0..100).filter(|x| outline.winding(Point::new(f64::from(*x), y)) != 0).count();
    assert!(wide(-3.0) > 2 * wide(-40.0) && wide(-40.0) > 0, "{} {}", wide(-3.0), wide(-40.0));
    assert!(reach_of("g").0.y1 > 10.0, "and a g hangs under it");
}

#[test]
fn words_between_two_lines_fill_the_room_between_them() {
    for text in ["Grace", "Amazing Grace\nhow sweet\nthe sound", "ЛЮБОВЬ"] {
        for align in [Align::Left, Align::Center, Align::Right] {
            let bent = made(text, &look(align), &along(&[&level(0.0), &level(1.0)])).unwrap();
            let Rect { x0, y0, x1, y1 } = bent.bounds;
            let whole = near(x0, 0.0, 0.5) && near(y0, 0.0, 0.5) && near(x1, 800.0, 0.5) && near(y1, 400.0, 0.5);
            assert!(whole, "{text}: {:?}", bent.bounds);
        }
    }
    // The size they are set at makes no difference.
    let sized = |size| {
        let style = BoxStyle { size, ..look(Align::Left) };
        made("Grace", &style, &along(&[&level(0.0), &level(1.0)])).unwrap().runs[0].letters.area()
    };
    assert!(near(sized(30.0) / sized(90.0), 1.0, 0.01), "{} {}", sized(30.0), sized(90.0));
}

/// A shorter line stands under the widest as it is aligned.
#[test]
fn shorter_lines_are_aligned() {
    let second = |align| {
        let bent = made("Amazing Grace\nhow", &look(align), &along(&[&level(0.0), &level(1.0)])).unwrap();
        bent.runs.iter().find(|run| run.line == 1).unwrap().letters.bounding_box()
    };
    assert!(near(second(Align::Left).x0, 0.0, 0.5) && near(second(Align::Right).x1, 800.0, 0.5));
    let middle = second(Align::Center);
    assert!(near(middle.center().x, 400.0, 0.5) && middle.width() < 400.0, "{middle:?}");
}

/// A room with a sloping floor: letters are higher where it is.
#[test]
fn letters_are_as_high_as_the_room_is_there() {
    let floor = [OutlineStep::Move([0.0, 0.25]), OutlineStep::Line([1.0, 1.0])];
    let bent = made("HHHHHHHH", &look(Align::Left), &along(&[&level(0.0), &floor])).unwrap();
    let letters = &bent.runs[0].letters;
    let height = |x: f64| (0..400).filter(|y| letters.winding(Point::new(x, f64::from(*y))) != 0).count();
    let tallest = |from: usize, to: usize| (from..to).map(|x| height(x as f64)).max().unwrap();
    assert!((100..135).contains(&tallest(0, 60)), "{}", tallest(0, 60));
    assert!((370..401).contains(&tallest(740, 800)), "{}", tallest(740, 800));
}

/// Along a level line the words are as they are laid out, letter for letter.
#[test]
fn words_on_a_level_line_are_as_they_are_set() {
    let bent = made("Hope", &look(Align::Left), &along(&[&level(0.5)])).unwrap();
    let layout = super::super::lay_out_within(&mut Fonts::bundled_only(), "Hope", &[], &look(Align::Left), 60.0, None);
    let row = rows(&layout, |_| Align::Left).unwrap().remove(0);
    let ink = row.ink.unwrap() + Vec2::new(-row.left, 200.0 - row.baseline);
    let bounds = bent.bounds;
    assert!(near(bounds.x0, ink.x0, 0.1) && near(bounds.x1, ink.x1, 0.1), "{bounds:?} {ink:?}");
    assert!(near(bounds.y0, ink.y0, 0.1) && near(bounds.y1, ink.y1, 0.1), "{bounds:?} {ink:?}");
}

#[test]
fn letters_on_an_arch_stand_on_it_and_the_line_before_over_them() {
    let bent = made("HHHHHHHHHH\nHHHHH", &look(Align::Center), &along(&[&arch()])).unwrap();
    let away = |line: usize, how: fn(f64, f64) -> f64, from: f64| {
        let run = bent.runs.iter().find(|run| run.line == line).unwrap();
        // How far from the middle, as a share of the ellipse.
        let far = |p: Point| ((p.x - 400.0) / 400.0).hypot((p.y - 200.0) / 200.0);
        let points = run.letters.elements().iter().filter_map(|step| step.end_point());
        points.map(far).fold(from, how)
    };
    let (on, over) = (away(1, f64::min, 9.0), away(0, f64::min, 9.0));
    assert!((0.95..1.03).contains(&on), "the last stands on the line: {on}");
    assert!(over > 1.1, "the first round it: {over}");
    let bounds = bent.bounds;
    assert!(near(bounds.center().x, 400.0, 3.0), "both are in the middle: {bounds:?}");
}

/// Words too long for their line are made smaller, and end with it.
#[test]
fn words_too_long_for_a_line_are_made_smaller() {
    let bent = made(&"Amazing Grace ".repeat(5), &look(Align::Left), &along(&[&level(0.5)])).unwrap();
    assert!(bent.bounds.x0 > -5.0 && bent.bounds.x1 < 805.0 && bent.bounds.width() > 700.0, "{:?}", bent.bounds);
    let as_set = made("Amazing Grace", &look(Align::Left), &along(&[&level(0.5)])).unwrap();
    assert!(bent.bounds.height() < 0.7 * as_set.bounds.height(), "their letters keep their form");
}

/// Under a bowl it is the other way round: the first line stands on it, the next outside.
#[test]
fn the_next_line_goes_round_the_first_in_a_bowl() {
    let k = 0.276_142;
    let bowl = [
        OutlineStep::Move([0.0, 0.5]),
        OutlineStep::Curve([0.0, 0.5 + k], [0.5 - k, 1.0], [0.5, 1.0]),
        OutlineStep::Curve([0.5 + k, 1.0], [1.0, 0.5 + k], [1.0, 0.5]),
    ];
    let bent = made("HHHHH\nHHHHH", &look(Align::Center), &along(&[&bowl])).unwrap();
    let feet: Vec<f64> = bent.runs.iter().map(|run| run.letters.bounding_box().y1).collect();
    assert!(near(feet[0], 400.0, 8.0) && feet[1] > 440.0, "{feet:?}");
}

/// Three lines to go by share the words out, one line to each.
#[test]
fn lines_are_shared_out() {
    let three = along(&[&level(0.2), &level(0.6), &level(1.0)]);
    let bent = made("One\nTwo\nThree", &look(Align::Left), &three).unwrap();
    let feet: Vec<f64> = bent.runs.iter().map(|run| run.letters.bounding_box().y1).collect();
    assert!(feet.iter().zip([80.0, 240.0, 400.0]).all(|(foot, line)| near(*foot, line, 2.0)), "{feet:?}");
    let rooms = along(&[&level(0.0), &level(0.4), &level(0.6), &level(1.0)]);
    let bent = made("One\nTwo", &look(Align::Left), &rooms).unwrap();
    let last = bent.runs[1].letters.bounding_box();
    assert!(near(last.y0, 240.0, 0.5) && near(last.y1, 400.0, 0.5), "{last:?}");
    // A short line in a room of its own is as much narrower than the widest as it is set.
    let bent = made("Happy\nBirthday", &look(Align::Center), &rooms).unwrap();
    let [happy, birthday] = [0, 1].map(|n| bent.runs[n].letters.bounding_box());
    assert!(near(birthday.width(), 800.0, 0.5) && (300.0..700.0).contains(&happy.width()), "{happy:?} {birthday:?}");
    assert!(near(happy.center().x, 400.0, 0.5), "{happy:?}");
}

/// What can't be bent is drawn straight, whole: a text too long, one that moves, a letter that is a
/// picture, lines that go nowhere.
#[test]
fn what_cannot_be_bent_is_drawn_straight() {
    let guide = along(&[&level(0.0), &level(1.0)]);
    let style = look(Align::Left);
    assert!(wanted(Some(&guide), &"a".repeat(400), &style).is_some());
    assert!(wanted(Some(&guide), &"ж".repeat(401), &style).is_none());
    assert!(wanted(Some(&guide), " \n ", &style).is_none() && wanted(None, "Hope", &style).is_none());
    let moving = BoxStyle { scroll: Scroll::Up, ..style.clone() };
    assert!(wanted(Some(&guide), "Hope", &moving).is_none());
    let nowhere = along(&[&[OutlineStep::Move([0.5, 0.5]), OutlineStep::Line([0.5, 0.5])], &level(1.0)]);
    assert!(made("Hope", &style, &nowhere).is_none());
    // Whether or not it is bent, a slide with such words is drawn, and says they fit when they do.
    for text in ["Hope".repeat(200), "Hope \u{1f600}".to_owned(), "Hope".to_owned()] {
        let mut object = Object::text(Role::primary(), text.clone());
        object.words_along = Some(guide.clone());
        let slide = Slide::new(vec![object]);
        let built = super::super::build_scene(&mut Fonts::bundled_only(), Some(&slide), &Theme::builtin(), 640, 360);
        assert!(!built.scene.encoding().is_empty(), "{text}");
        assert_eq!(text.len() > 400, crate::words_overflow(&mut Fonts::bundled_only(), &slide, &Theme::builtin()));
    }
}

/// Words of their own colour, underlined and with a colour behind them, bend with the rest.
#[test]
fn looks_of_single_words_are_bent_with_them() {
    let red = Rgba::rgb(255, 0, 0);
    let own = sp_model::SpanStyle {
        fill: Some(red),
        highlight: Some(Rgba::WHITE),
        underline: Some(true),
        ..Default::default()
    };
    let spans = [TextSpan::new(0, 7, own)];
    let guide = along(&[&arch()]);
    let bent =
        bend(&mut Fonts::bundled_only(), ("Amazing Grace", &spans, &[]), &look(Align::Center), ROOM, &guide).unwrap();
    let [first, second] = &bent.runs[..] else { panic!("{}", bent.runs.len()) };
    assert_eq!((first.ink, second.ink), (Some(red), None));
    assert!(!first.bars.is_empty() && second.bars.is_empty() && first.behind.len() == 1);
    let (behind, letters) = (first.behind[0].1.bounding_box(), first.letters.bounding_box());
    assert!(behind.contains_rect(letters.inset(-1.0)), "{behind:?} {letters:?}");
}

/// The words are bent once: drawn again they come from what is kept, until anything of them changes.
#[test]
fn bent_words_are_kept() {
    let mut fonts = Fonts::bundled_only();
    let guide = along(&[&arch()]);
    let style = look(Align::Left);
    let mut get = |text: &str, room| bent(&mut fonts, (text, &[], &[]), &style, room, &guide).unwrap();
    let first = get("Hope", ROOM);
    assert!(Arc::ptr_eq(&first, &get("Hope", ROOM)));
    assert!(!Arc::ptr_eq(&first, &get("Hope!", ROOM)) && !Arc::ptr_eq(&first, &get("Hope", (700.0, 400.0))));
    for n in 0..40 {
        get(&n.to_string(), ROOM);
    }
    assert!(!Arc::ptr_eq(&first, &get("Hope", ROOM)), "only the newest are kept");
}

/// Testing aid: how long three boxes of words take to bend the first time (`--ignored --nocapture`).
#[test]
#[ignore = "a measurement"]
fn time_to_bend_three_boxes() {
    let mut fonts = Fonts::bundled_only();
    let guides = [along(&[&arch()]), along(&[&arch(), &level(1.0)]), along(&[&level(0.0), &level(1.0)])];
    let texts = ["Amazing Grace how sweet the sound", "Christmas Eve\nCandlelight Service", "Добро пожаловать"];
    let object = |bends: bool| {
        let boxes = texts.iter().zip(&guides).map(|(text, guide)| Object {
            words_along: bends.then(|| guide.clone()),
            ..Object::text(Role::primary(), *text)
        });
        Slide::new(boxes.collect())
    };
    assert!(matches!(object(true).objects[0].kind, ObjectKind::Text { .. }));
    for bends in [false, true] {
        let slide = object(bends);
        for turn in 0..3 {
            let start = std::time::Instant::now();
            super::super::build_scene(&mut fonts, Some(&slide), &Theme::builtin(), 1920, 1080);
            eprintln!("bent {bends}, drawn {turn}: {:?}", start.elapsed());
        }
    }
}
