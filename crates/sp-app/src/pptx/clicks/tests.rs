use super::super::tests::{frame, frame_so_high, numbered_saver, on, text_shape, xfrm};
use super::*;

/// An effect as the program writes it: its class, its number and form, when it goes ("click", "with",
/// "after"), its own wait, what it is made of, and what comes after that.
fn effect(class: &str, preset: [u32; 2], when: &str, wait: u32, made_of: &str, then: &str) -> String {
    let [id, form] = preset;
    format!(
        "<p:par><p:cTn presetID=\"{id}\" presetClass=\"{class}\" presetSubtype=\"{form}\" nodeType=\"{when}Effect\">\
         <p:stCondLst><p:cond delay=\"{wait}\"/></p:stCondLst><p:childTnLst>{made_of}</p:childTnLst>{then}</p:cTn></p:par>"
    )
}

fn target(shape: u32, part: &str) -> String {
    format!("<p:tgtEl><p:spTgt spid=\"{shape}\">{part}</p:spTgt></p:tgtEl>")
}

/// Shows a thing, and takes so many thousandths of a second over it.
fn shows(shape: u32, part: &str, long: u32) -> String {
    let on = target(shape, part);
    format!(
        "<p:set><p:cBhvr><p:cTn dur=\"1\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst></p:cTn>{on}<p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr></p:set>\
         <p:animEffect><p:cBhvr><p:cTn dur=\"{long}\"/>{on}</p:cBhvr></p:animEffect>"
    )
}

fn comes(when: &str, wait: u32, shape: u32, part: &str) -> String {
    effect("entr", [10, 0], when, wait, &shows(shape, part, 500), "")
}

fn lines(from: u32, to: u32) -> String {
    format!("<p:txEl><p:pRg st=\"{from}\" end=\"{to}\"/></p:txEl>")
}

/// What goes together, so many thousandths of a second after the press.
fn group(wait: u32, effects: &[String]) -> String {
    let inside = effects.concat();
    format!(
        "<p:par><p:cTn><p:stCondLst><p:cond delay=\"{wait}\"/></p:stCondLst><p:childTnLst>{inside}</p:childTnLst></p:cTn></p:par>"
    )
}

fn step(begins: &str, groups: &[String]) -> String {
    let inside = groups.concat();
    format!(
        "<p:par><p:cTn><p:stCondLst><p:cond delay=\"indefinite\"/>{begins}</p:stCondLst><p:childTnLst>{inside}</p:childTnLst></p:cTn></p:par>"
    )
}

fn press(effects: &[String]) -> String {
    step("", &[group(0, effects)])
}

const WITH_SLIDE: &str = "<p:cond evt=\"onBegin\" delay=\"0\"><p:tn val=\"2\"/></p:cond>";

fn sequence(kind: &str, steps: &[String]) -> String {
    let inside = steps.concat();
    format!("<p:seq><p:cTn nodeType=\"{kind}\"><p:childTnLst>{inside}</p:childTnLst></p:cTn></p:seq>")
}

fn timed(sequences: &str) -> String {
    format!(
        "<p:sld xmlns:p=\"p\"><p:timing><p:tnLst><p:par><p:cTn nodeType=\"tmRoot\"><p:childTnLst>{sequences}</p:childTnLst></p:cTn></p:par></p:tnLst></p:timing></p:sld>"
    )
}

/// One effect in a line: `press+wait what shape part length`.
fn said(effect: &Effect) -> String {
    let part = match effect.part {
        Part::Whole => String::new(),
        Part::Ground => " ground".to_owned(),
        Part::Paragraphs([from, to]) => format!(" {from}-{to}"),
        Part::Piece => " piece".to_owned(),
    };
    let does = format!("{:?}", effect.does).to_lowercase();
    let round = if effect.repeats { " round" } else { "" };
    format!("{}+{:.3} {does} {}{part} {:.3}{round}", effect.click, effect.after, effect.shape, effect.seconds)
}

fn read(sequences: &str) -> (usize, Vec<String>) {
    let xml = timed(sequences);
    let slide = Document::parse(&xml).unwrap();
    let found = clicks(&slide).unwrap();
    assert!(!found.cut_short);
    (found.presses, found.effects.iter().map(said).collect())
}

fn main(steps: &[String]) -> (usize, Vec<String>) {
    read(&sequence("mainSeq", steps))
}

#[test]
fn boxes_that_take_turns_paragraph_by_paragraph_keep_the_files_order() {
    let (presses, all) = main(&[
        press(&[comes("click", 0, 4, &lines(0, 0))]),
        press(&[comes("click", 0, 5, &lines(0, 0))]),
        press(&[comes("click", 0, 4, &lines(1, 2)), comes("with", 0, 6, "")]),
        press(&[comes("click", 0, 5, &lines(3, 3))]),
    ]);
    assert_eq!(presses, 4);
    assert_eq!(
        all,
        [
            "1+0.000 comes 4 0-0 0.500",
            "2+0.000 comes 5 0-0 0.500",
            "3+0.000 comes 4 1-2 0.500",
            "3+0.000 comes 6 0.500",
            "4+0.000 comes 5 3-3 0.500"
        ]
    );
}

#[test]
fn what_follows_by_itself_is_so_many_seconds_after_its_press() {
    let first = group(0, &[comes("click", 0, 4, ""), comes("with", 250, 5, "")]);
    let later = group(750, &[comes("after", 1_000, 6, "")]);
    assert_eq!(
        main(&[step("", &[first, later])]),
        (
            1,
            vec![
                "1+0.000 comes 4 0.500".to_owned(),
                "1+0.250 comes 5 0.500".to_owned(),
                "1+1.750 comes 6 0.500".to_owned()
            ]
        )
    );
}

#[test]
fn what_begins_with_the_slide_takes_no_press() {
    let begins = step(WITH_SLIDE, &[group(0, &[comes("after", 0, 4, "")])]);
    let (presses, all) = main(&[begins, press(&[comes("click", 0, 5, "")])]);
    assert_eq!(presses, 1);
    assert_eq!(all, ["0+0.000 comes 4 0.500", "1+0.000 comes 5 0.500"]);
}

#[test]
fn a_box_has_its_ground_and_its_words_apart() {
    let (_, all) = main(&[
        press(&[comes("click", 0, 4, "<p:bg/>"), comes("with", 0, 4, &lines(0, 0))]),
        press(&[comes("click", 0, 4, "<p:txEl><p:charRg st=\"0\" end=\"3\"/></p:txEl>")]),
        press(&[comes("click", 0, 7, "<p:graphicEl><a:chart xmlns:a=\"a\" seriesIdx=\"0\"/></p:graphicEl>")]),
        press(&[comes("click", 0, 4, &lines(5, 2))]),
    ]);
    assert_eq!(
        all,
        [
            "1+0.000 comes 4 ground 0.500",
            "1+0.000 comes 4 0-0 0.500",
            "2+0.000 comes 4 piece 0.500",
            "3+0.000 comes 7 piece 0.500",
            "4+0.000 comes 4 2-5 0.500"
        ]
    );
}

#[test]
fn what_goes_changes_or_plays_is_told_apart() {
    let grows = format!("<p:animScale><p:cBhvr><p:cTn dur=\"2000\"/>{}</p:cBhvr></p:animScale>", target(5, ""));
    let plays = format!("<p:cmd cmd=\"playFrom(0)\"><p:cBhvr><p:cTn dur=\"9000\"/>{}</p:cBhvr></p:cmd>", target(6, ""));
    let round = effect("emph", [6, 0], "with", 0, &grows, "").replace("presetID", "repeatCount=\"3000\" presetID");
    // (Hidden at the end of what takes it away.)
    let goes = format!(
        "<p:animEffect><p:cBhvr><p:cTn dur=\"500\"/>{on}</p:cBhvr></p:animEffect>\
         <p:set><p:cBhvr><p:cTn dur=\"1\"><p:stCondLst><p:cond delay=\"499\"/></p:stCondLst></p:cTn>{on}</p:cBhvr></p:set>",
        on = target(4, "")
    );
    let (presses, all) = main(&[
        press(&[effect("exit", [10, 0], "click", 0, &goes, ""), round]),
        press(&[effect("mediacall", [1, 0], "click", 0, &plays, "")]),
        // One that changes nothing we know of is a press all the same.
        press(&[]),
    ]);
    assert_eq!(presses, 3);
    assert_eq!(all, ["1+0.000 leaves 4 0.500", "1+0.000 changes 5 2.000 round", "2+0.000 starts 6 9.000"]);
}

#[test]
fn what_is_hidden_once_it_was_shown_leaves() {
    let hides = |how: &str| {
        let on = target(4, "");
        format!(
            "<p:subTnLst><p:set><p:cBhvr><p:cTn {how} dur=\"1\"/>{on}<p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr>\
             <p:to><p:strVal val=\"hidden\"/></p:to></p:set></p:subTnLst>"
        )
    };
    let came = |then: &str| press(&[effect("entr", [10, 0], "click", 0, &shows(4, "", 500), then)]);
    let next = came(&hides("masterRel=\"nextClick\" afterEffect=\"1\""));
    let other = press(&[comes("click", 0, 5, "")]);
    let (_, all) = main(&[next.clone(), other]);
    assert_eq!(all, ["1+0.000 comes 4 0.500", "2+0.000 leaves 4 0.000", "2+0.000 comes 5 0.500"]);
    // After the last press the next slide comes.
    assert_eq!(main(&[next]).1, ["1+0.000 comes 4 0.500"]);
    let ended = came(&hides("masterRel=\"sameClick\" afterEffect=\"1\""));
    assert_eq!(main(&[ended]).1, ["1+0.000 comes 4 0.500", "1+0.500 leaves 4 0.000"]);
    // A sound that goes with it hides nothing.
    assert_eq!(main(&[came("<p:subTnLst><p:audio/></p:subTnLst>")]).1, ["1+0.000 comes 4 0.500"]);
}

#[test]
fn a_click_on_a_thing_is_no_press() {
    let by_a_thing = sequence("interactiveSeq", &[press(&[comes("click", 0, 9, "")])]);
    let xml = timed(&format!("{}{by_a_thing}", sequence("mainSeq", &[press(&[comes("click", 0, 4, "")])])));
    let slide = Document::parse(&xml).unwrap();
    let found = clicks(&slide).unwrap();
    assert_eq!((found.presses, found.effects.len()), (1, 1));
    assert_eq!(found.by_things, [("9", Does::Comes)]);
    let none = Document::parse("<p:sld xmlns:p=\"p\"/>").unwrap();
    assert!(clicks(&none).is_none());
}

#[test]
fn each_of_the_programs_effects_has_one_of_ours() {
    let of = |preset: [u32; 2]| {
        let xml = timed(&sequence("mainSeq", &[press(&[effect("entr", preset, "click", 0, &shows(4, "", 500), "")])]));
        let slide = Document::parse(&xml).unwrap();
        clicks(&slide).unwrap().effects[0].ours()
    };
    let sides = [[2, 1], [2, 2], [2, 4], [2, 8], [2, 12], [2, 0]].map(|preset| of(preset).1);
    use Direction::{FromBottom, FromLeft, FromRight, FromTop};
    assert_eq!(sides, [FromTop, FromRight, FromBottom, FromLeft, FromBottom, FromBottom]);
    assert_eq!(of([2, 4]).0, BuildEffect::Fly);
    assert_eq!(of([23, 16]).0, BuildEffect::Zoom);
    assert_eq!(
        (of([10, 0]).0, of([42, 0]).0, of([999, 0]).0),
        (BuildEffect::Dissolve, BuildEffect::Dissolve, BuildEffect::Dissolve)
    );
    // One that only shows the thing takes no time.
    let shown = format!("<p:set><p:cBhvr><p:cTn dur=\"1\"/>{}</p:cBhvr></p:set>", target(4, ""));
    assert_eq!(main(&[press(&[effect("entr", [1, 0], "click", 0, &shown, "")])]).1, ["1+0.000 comes 4 0.000"]);
}

#[test]
fn a_made_up_file_ends() {
    let many: Vec<String> = (0..3_000).map(|at| press(&[comes("click", 4_000_000_000, at, "")])).collect();
    let xml = timed(&sequence("mainSeq", &many));
    let slide_of_many = Document::parse(&xml).unwrap();
    let found = clicks(&slide_of_many).unwrap();
    assert!(found.cut_short);
    assert_eq!(found.effects.len(), MOST_EFFECTS);
    assert!(found.effects.iter().all(|effect| effect.after <= LONGEST));
    // One effect on many things, some of them again and again.
    let all: String = (0..3_000).map(|at| shows(at % 1_500, "", 500)).collect();
    let (_, effects) = main(&[press(&[effect("entr", [10, 0], "click", 0, &all, "")])]);
    assert_eq!(effects.len(), 1_500);
    // Numbers that are none.
    let odd = comes("click", 0, 4, &lines(0, 0)).replace("delay=\"0\"", "delay=\"NaN\"").replace("500", "-5");
    assert_eq!(main(&[press(&[odd])]).1, ["1+0.000 comes 4 0-0 0.000"]);
}

/// A shape with words, by its id; `look` is its fill and line.
fn words_in(id: u32, x: i64, look: &str, paragraphs: &str) -> String {
    text_shape("Box", "", &(xfrm(x, 600_000, 4_000_000, 5_500_000) + look), paragraphs)
        .replace("id=\"2\"", &format!("id=\"{id}\""))
}

fn paragraph(words: &str) -> String {
    format!("<a:p><a:r><a:t>{words}</a:t></a:r></a:p>")
}

const BLUE: &str = "<a:solidFill><a:srgbClr val=\"203864\"/></a:solidFill>";

/// A deck of one slide with these shapes, which goes through these steps.
fn deck_of(shapes: &str, sequences: &str) -> Vec<u8> {
    deck_so_high(5_143_500, shapes, sequences)
}

fn deck_so_high(high: usize, shapes: &str, sequences: &str) -> Vec<u8> {
    let timing = timed(sequences);
    let timing = &timing[timing.find("<p:timing>").unwrap()..];
    let slide = super::super::tests::slide("", "", shapes).replace("</p:sld>", timing);
    frame_so_high(high, &[(String::new(), slide, vec![])], vec![])
}

fn come_in(deck: &[u8]) -> (Vec<Object>, Vec<String>) {
    let mut read = super::super::read(deck, "D.pptx", 300, &mut numbered_saver(), &on).unwrap();
    (read.slides.remove(0).objects, read.check.into_iter().flat_map(|(_, why)| why).collect())
}

/// An object's moments, each in a line: `press+wait comes|leaves part effect length`.
fn moments(object: &Object) -> Vec<String> {
    let said = |moment: &Moment| {
        let does = if moment.leaves { "leaves" } else { "comes" };
        let Moment { click, after, part, effect, seconds, .. } = moment;
        format!("{click}+{after:.1} {does} {part:?} {effect:?} {seconds:.1}")
    };
    object.moments.iter().map(said).collect()
}

fn with_words<'a>(objects: &'a [Object], words: &str) -> &'a Object {
    objects.iter().find(|object| object.as_text().is_some_and(|text| text.contains(words))).unwrap()
}

/// Two languages side by side, whose lines take turns: fourteen presses. The left box has a colour,
/// which comes first; the right one has none, so the press for it shows nothing. The left one's second
/// paragraph has a line break in it, and its third is empty.
fn two_languages() -> (String, String) {
    let left = [
        paragraph("Peace be with you"),
        "<a:p><a:r><a:t>A new day</a:t></a:r><a:br/><a:r><a:t>has come</a:t></a:r></a:p>".to_owned(),
        "<a:p/>".to_owned(),
        paragraph("We give thanks"),
        paragraph("We sing together"),
        paragraph("We pray together"),
        paragraph("Go in peace"),
    ];
    let right = ["Friede sei mit dir", "Ein neuer Tag", "Wir danken", "Wir singen", "Wir beten", "Geht in Frieden"];
    let shapes =
        words_in(4, 300_000, BLUE, &left.concat()) + &words_in(5, 4_800_000, "", &right.map(paragraph).concat());
    let mut steps = Vec::new();
    for (shape, part) in [(4, "<p:bg/>".to_owned()), (4, lines(0, 0)), (5, "<p:bg/>".to_owned()), (5, lines(0, 0))] {
        steps.push(press(&[comes("click", 0, shape, &part)]));
    }
    for (at, of_left) in [[1, 1], [2, 3], [4, 4], [5, 5], [6, 6]].into_iter().enumerate() {
        let of_right = at as u32 + 1;
        steps.push(press(&[comes("click", 0, 4, &lines(of_left[0], of_left[1]))]));
        steps.push(press(&[comes("click", 0, 5, &lines(of_right, of_right))]));
    }
    assert_eq!(steps.len(), 14);
    (shapes, sequence("mainSeq", &steps))
}

/// Three boxes in one place: the first flies in with the second half a second after it; the third takes
/// the first one's place once that has faded out; the second goes at once, and the first comes again.
fn one_after_the_other() -> (String, String) {
    let boxes = [(4, "First"), (5, "Second"), (6, "Third")];
    let shapes = boxes.map(|(id, words)| words_in(id, 300_000 * i64::from(id), "", &paragraph(words))).concat();
    let gone = |shape: u32| format!("<p:set><p:cBhvr><p:cTn dur=\"1\"/>{}</p:cBhvr></p:set>", target(shape, ""));
    let steps = [
        step(
            "",
            &[
                group(0, &[effect("entr", [2, 8], "click", 0, &shows(4, "", 1_000), "")]),
                group(1_000, &[comes("after", 500, 5, "")]),
            ],
        ),
        step(
            "",
            &[
                group(0, &[effect("exit", [10, 0], "click", 0, &shows(4, "", 1_500), "")]),
                group(1_500, &[comes("after", 0, 6, "")]),
            ],
        ),
        press(&[
            effect("exit", [1, 0], "click", 0, &gone(5), ""),
            effect("entr", [23, 0], "with", 0, &shows(4, "", 500), ""),
        ]),
    ];
    (shapes, sequence("mainSeq", &steps))
}

#[test]
fn what_left_comes_again_and_what_waits_waits() {
    let (shapes, sequences) = one_after_the_other();
    let (objects, check) = come_in(&deck_of(&shapes, &sequences));
    assert_eq!(check, Vec::<String>::new());
    let first = ["1+0.0 comes Whole Fly 1.0", "2+0.0 leaves Whole Dissolve 1.5", "3+0.0 comes Whole Zoom 0.5"];
    assert_eq!(moments(with_words(&objects, "First")), first);
    let second = ["1+1.5 comes Whole Dissolve 0.5", "3+0.0 leaves Whole Dissolve 0.0"];
    assert_eq!(moments(with_words(&objects, "Second")), second);
    assert_eq!(moments(with_words(&objects, "Third")), ["2+1.5 comes Whole Dissolve 0.5"]);
}

#[test]
fn two_languages_that_take_turns_come_in_press_by_press() {
    let (shapes, sequences) = two_languages();
    let (objects, check) = come_in(&deck_of(&shapes, &sequences));
    assert_eq!(check, Vec::<String>::new());
    let said = |press: u16, part: &str| format!("{press}+0.0 comes {part} Dissolve 0.5");
    let ground = objects.iter().find(|object| object.fill == Some(Rgba::rgb(0x20, 0x38, 0x64))).unwrap();
    assert_eq!(moments(ground), [said(1, "Whole")]);
    // As a text box it is one object with its words.
    let (as_box, _) = come_in(&deck_of(&shapes.replace("<p:cNvSpPr/>", "<p:cNvSpPr txBox=\"1\"/>"), &sequences));
    let words = with_words(&as_box, "Peace");
    assert_eq!((moments(words)[0].clone(), moments(words).len(), words.fill), (said(1, "Ground"), 7, ground.fill));
    let mut left = moments(with_words(&objects, "Peace"));
    left.retain(|moment| moment.contains("Paragraphs"));
    let lines = |press: u16, from: u16, to: u16| said(press, &format!("Paragraphs({from}, {to})"));
    assert_eq!(
        left,
        [lines(2, 0, 0), lines(5, 1, 1), lines(7, 2, 3), lines(9, 4, 4), lines(11, 5, 5), lines(13, 6, 6)],
        "the line after a break is no paragraph of its own"
    );
    // (The third press is one, though it shows nothing.)
    let mut right = moments(with_words(&objects, "Friede"));
    assert_eq!(right.pop().unwrap(), "3+0.0 comes Nothing Dissolve 0.0");
    assert_eq!(
        right,
        [4, 6, 8, 10, 12, 14].into_iter().zip(0..).map(|(press, at)| lines(press, at, at)).collect::<Vec<_>>()
    );
}

#[test]
fn lines_left_out_above_the_words_are_not_counted() {
    let empty = "<a:p><a:endParaRPr sz=\"4000\"/></a:p>";
    let large = |words: &str| paragraph(words).replace("<a:t>", "<a:rPr sz=\"4000\"/><a:t>");
    let come = |high: i64| {
        let shape = text_shape(
            "Title",
            "",
            &xfrm(0, 0, 8_000_000, high),
            &[empty, &large("Grace to you"), &large("Peace"), empty].concat(),
        )
        .replace("<a:bodyPr/>", "<a:bodyPr anchor=\"ctr\"><a:normAutofit fontScale=\"90000\"/></a:bodyPr>");
        let steps = [press(&[comes("click", 0, 2, &lines(1, 1))]), press(&[comes("click", 0, 2, &lines(2, 2))])];
        let (objects, _) = come_in(&deck_of(&shape, &sequence("mainSeq", &steps)));
        let words = with_words(&objects, "Peace");
        (words.as_text().unwrap().to_owned(), [0, 1].map(|at| words.moments[at].part))
    };
    let parts = |first: u16| [first, first + 1].map(|at| MomentPart::Paragraphs(at, at));
    assert_eq!(come(1_400_000), ("Grace to you\nPeace".to_owned(), parts(0)), "too low for all the lines");
    assert_eq!(come(4_000_000), ("\nGrace to you\nPeace\n".to_owned(), parts(1)), "room for all of them");
}

#[test]
fn what_leaves_and_what_waits_does_so_on_every_object_of_its_shape() {
    let grouped = format!(
        "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"30\" name=\"G\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm>\
         <a:off x=\"0\" y=\"0\"/><a:ext cx=\"9000000\" cy=\"6000000\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"9000000\" cy=\"6000000\"/>\
         </a:xfrm></p:grpSpPr>{}{}</p:grpSp>",
        words_in(6, 300_000, BLUE, &paragraph("One")),
        words_in(7, 4_800_000, "", &paragraph("Two"))
    );
    let still = words_in(8, 300_000, "", &paragraph("Always here"));
    let leaves = effect("exit", [10, 0], "click", 0, &shows(30, "", 1_500), "");
    let flies = effect("entr", [2, 1], "after", 250, &shows(4, "", 500), "");
    let steps = [
        step(WITH_SLIDE, &[group(500, &[comes("after", 0, 30, "")])]),
        step("", &[group(0, &[leaves]), group(1_500, &[flies])]),
    ];
    let shapes = grouped + &still + &words_in(4, 300_000, "", &paragraph("Instead"));
    let (objects, check) = come_in(&deck_of(&shapes, &sequence("mainSeq", &steps)));
    assert_eq!(check, Vec::<String>::new());
    let both = ["0+0.5 comes Whole Dissolve 0.5", "1+0.0 leaves Whole Dissolve 1.5"];
    for of_group in ["One", "Two"] {
        assert_eq!(moments(with_words(&objects, of_group)), both, "{of_group}");
    }
    assert_eq!(objects.iter().filter(|object| !object.moments.is_empty() && moments(object) != both).count(), 1);
    let instead = with_words(&objects, "Instead");
    assert_eq!(moments(instead), ["1+1.8 comes Whole Fly 0.5"]);
    assert_eq!(instead.moments[0].direction, Direction::FromTop);
    assert_eq!(moments(with_words(&objects, "Always")), Vec::<String>::new());
}

/// Beside a slide of 4:3 there is room on ours, where PowerPoint shows nothing.
#[test]
fn what_hangs_over_the_edge_of_a_narrower_slide_is_cut_there() {
    let shape = |id: u32, x: i64, wide: i64, turn: &str, look: &str| {
        text_shape(
            "Box",
            "",
            &(xfrm(x, 600_000, wide, 1_000_000).replace("<a:xfrm", &format!("<a:xfrm{turn}")) + look),
            "",
        )
        .replace("id=\"2\"", &format!("id=\"{id}\""))
        .replace("name=\"Box\"", &format!("name=\"{id}\""))
    };
    let line = "<a:ln w=\"254000\"><a:solidFill><a:srgbClr val=\"203864\"/></a:solidFill></a:ln>";
    let shapes = [
        shape(3, 0, 9_144_000, "", BLUE),
        shape(4, 8_144_000, 2_000_000, "", BLUE),
        shape(5, 9_500_000, 500_000, "", BLUE),
        shape(6, 0, 9_144_000, "", &format!("{BLUE}{line}")),
        shape(7, 7_600_000, 1_500_000, "", BLUE),
        shape(8, 7_600_000, 1_500_000, " rot=\"2700000\"", BLUE),
        shape(9, 1_000_000, 1_000_000, "", BLUE),
        shape(10, 1_000_000, 1_000_000, "", BLUE),
        // Words that hang over keep their letters, and what fills our whole screen goes on doing so.
        words_in(11, 8_144_000, "", &paragraph("Success")),
        text_shape("Box", "", &(xfrm(-2_000_000, 0, 13_144_000, 6_858_000) + BLUE), "")
            .replace("id=\"2\"", "id=\"12\"")
            .replace("name=\"Box\"", "name=\"12\""),
    ];
    let flies = effect("entr", [2, 2], "click", 0, &shows(9, "", 500), "");
    let steps = [press(&[flies]), press(&[comes("click", 0, 10, "")])];
    let cut = |high: usize| {
        let (objects, check) = come_in(&deck_so_high(high, &shapes.concat(), &sequence("mainSeq", &steps)));
        assert_eq!(check, Vec::<String>::new());
        let ground = objects.iter().find(|object| object.frame == Some(sp_model::WHOLE_SLIDE)).expect("a background");
        assert_eq!(ground.cut, None, "it fills all of ours");
        let edges = objects.iter().filter_map(|object| {
            assert!(object.cut.is_none_or(|cut| Some(cut.placed) == object.frame));
            Some((object.name.clone(), object.shown_within()?))
        });
        edges.collect::<Vec<_>>()
    };
    let four_by_three = cut(6_858_000);
    let names: Vec<_> = four_by_three.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["4", "5", "6", "8", "9"]);
    let edge = SlideRect { x: 240.0, y: 0.0, w: 1440.0, h: 1080.0 };
    assert!(four_by_three.iter().all(|(_, at)| *at == edge), "{four_by_three:?}");
    assert_eq!(cut(5_143_500), [], "one as wide as ours has no room beside it");
}

#[test]
fn a_picture_with_clear_parts_is_cut_there_even_if_it_fills_our_screen() {
    let picture = |link: &str, fill: &str| {
        format!(
            "<p:pic><p:nvPicPr><p:cNvPr id=\"4\" name=\"{link}\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>\
             <p:blipFill><a:blip r:embed=\"{link}\"/><a:stretch/></p:blipFill>\
             <p:spPr>{}<a:prstGeom prst=\"rect\"/>{fill}</p:spPr></p:pic>",
            xfrm(-2_000_000, -1_000_000, 13_144_000, 8_858_000)
        )
    };
    let shapes = ["rId2", "rId3", "rId4"].map(|link| picture(link, "")).concat() + &picture("rId3", BLUE);
    let links = vec![
        ("rId2", "image", "../media/image1.jpg"),
        ("rId3", "image", "../media/image2.png"),
        ("rId4", "image", "../media/image3.png"),
    ];
    let png = |last: u8| {
        let dots =
            image::RgbaImage::from_fn(8, 8, |x, y| image::Rgba([0, 0, 200, if x + y == 14 { last } else { 255 }]));
        let mut file = std::io::Cursor::new(Vec::new());
        dots.write_to(&mut file, image::ImageFormat::Png).unwrap();
        file.into_inner()
    };
    let deck = frame_so_high(
        6_858_000,
        &[(String::new(), super::super::tests::slide("", "", &shapes), links)],
        vec![
            ("ppt/media/image1.jpg".to_owned(), b"\xff\xd8\xff only its first bytes".to_vec()),
            ("ppt/media/image2.png".to_owned(), png(0)),
            ("ppt/media/image3.png".to_owned(), png(255)),
        ],
    );
    let (objects, _) = come_in(&deck);
    let cut: Vec<_> = objects.iter().map(|object| object.cut.is_some()).collect();
    let what = "the background, a photo, one with a clear dot, one that could have some, and one on a colour";
    assert_eq!(cut, [false, false, true, false, false], "{what}");
}

#[test]
fn what_is_not_followed_is_said_and_there_from_the_start() {
    let shapes = words_in(4, 300_000, "", &paragraph("One")) + &words_in(5, 4_800_000, "", &paragraph("Two"));
    let come = |sequences: &str| {
        let (objects, check) = come_in(&deck_of(&shapes, sequences));
        (["One", "Two"].map(|words| moments(with_words(&objects, words)).len()), check)
    };
    let at_once = vec!["what comes and goes by animation shows all at once".to_owned()];
    let changed = vec!["a move or a change by animation was left out".to_owned()];
    let first = press(&[comes("click", 0, 4, "")]);
    let second = |effects: &str| sequence("mainSeq", &[first.clone(), press(&[effects.to_owned()])]);
    assert_eq!(come(&second(&comes("click", 0, 5, ""))), ([1, 1], vec![]));
    // At a click on a thing, not at a press.
    let on_a_thing = sequence("interactiveSeq", &[press(&[comes("click", 0, 5, "")])]);
    assert_eq!(come(&(sequence("mainSeq", std::slice::from_ref(&first)) + &on_a_thing)), ([1, 0], at_once.clone()));
    // Letter by letter as a range of letters, and a colour that changes.
    let letters = "<p:txEl><p:charRg st=\"0\" end=\"1\"/></p:txEl>";
    assert_eq!(come(&second(&comes("click", 0, 5, letters))), ([1, 1], at_once));
    let colour = effect("emph", [19, 0], "click", 0, &shows(5, "", 500), "");
    assert_eq!(come(&second(&colour)), ([1, 1], changed.clone()), "it is a press all the same");
    let pause = format!("<p:cmd type=\"call\" cmd=\"togglePause\"><p:cBhvr>{}</p:cBhvr></p:cmd>", target(5, ""));
    let pause = effect("mediacall", [2, 0], "click", 0, &pause, "");
    assert_eq!(come(&second(&pause)), ([1, 1], changed.clone()), "a film that stops there plays on here");
    let round = comes("click", 0, 5, "").replace("presetClass", "repeatCount=\"3000\" presetClass");
    assert_eq!(come(&second(&round)), ([1, 1], changed));
}

#[test]
fn a_slide_that_goes_on_by_time_is_said_to_wait() {
    let said = |transition: &str| {
        let slide = super::super::tests::slide("", "", &words_in(4, 300_000, "", &paragraph("One")));
        come_in(&frame(&[(String::new(), slide.replace("</p:sld>", &format!("{transition}</p:sld>")), vec![])], vec![]))
            .1
    };
    let waits = ["goes on by itself after a time in the file; here it waits for Next"];
    assert_eq!(said("<p:transition spd=\"slow\"><p:fade/></p:transition>"), [""; 0]);
    assert_eq!(said("<p:transition advClick=\"0\" advTm=\"5000\"/>"), waits);
    let newer = "<mc:AlternateContent><mc:Choice Requires=\"p14\"><p:transition advTm=\"0\"/></mc:Choice>\
        <mc:Fallback><p:transition advTm=\"0\"/></mc:Fallback></mc:AlternateContent>";
    assert_eq!(said(newer), waits, "once, though the file has it twice");
}

/// Testing aid: `SP_WRITE_CLICKS_PPTX=<file>` writes a deck of the two made-up slides.
#[test]
#[ignore = "writes the deck to try programs with; needs SP_WRITE_CLICKS_PPTX"]
fn write_the_made_up_deck() {
    let Some(file) = std::env::var_os("SP_WRITE_CLICKS_PPTX") else { return };
    let slides = [two_languages(), one_after_the_other()].map(|(shapes, sequences)| {
        let timing = timed(&sequences);
        let timing = &timing[timing.find("<p:timing>").unwrap()..];
        (String::new(), super::super::tests::slide("", "", &shapes).replace("</p:sld>", timing), vec![])
    });
    std::fs::write(file, frame(&slides, vec![])).unwrap();
}

/// Testing aid: `SP_CLICKS_OF=<file with a deck a line>` prints what each slide's animation does.
#[test]
#[ignore = "reads the decks a list names and prints their clicks"]
fn the_clicks_of_decks() {
    let Some(list) = std::env::var_os("SP_CLICKS_OF") else { return };
    for (at, deck) in std::fs::read_to_string(list).unwrap().lines().enumerate() {
        let Ok(file) = std::fs::File::open(deck) else { continue };
        let Ok(mut zip) = zip::ZipArchive::new(file) else { continue };
        for entry in 0..zip.len() {
            let Ok(name) = zip.by_index_raw(entry).map(|e| sp_model::zip_entry_name(e.name_raw())) else { continue };
            let number = name.strip_prefix("ppt/slides/slide").and_then(|name| name.strip_suffix(".xml"));
            let Some(number) = number else { continue };
            let Ok(bytes) = sp_model::bounded_zip::read_entry(&mut zip, entry, 20_000_000) else { continue };
            let xml = letters_of(&bytes);
            let Ok(slide) = Document::parse(&xml) else { continue };
            let Some(found) = clicks(&slide) else { continue };
            println!("\nCLICKS {at} {number} presses {} by things {}", found.presses, found.by_things.len());
            found.effects.iter().for_each(|effect| println!("CLICKS {at} {number} {}", said(effect)));
        }
    }
}
