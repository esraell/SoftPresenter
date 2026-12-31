use super::super::tests::*;
use super::*;

const FILM: &[u8] = b"\0\0\0\x18ftypmp42\0\0\0\0mp42isom";
const STARTS: &str = "<p:cond delay=\"indefinite\"/><p:cond evt=\"onBegin\" delay=\"0\"><p:tn val=\"2\"/></p:cond>";

struct Folder(std::path::PathBuf);

impl Folder {
    fn new() -> Folder {
        let folder = crate::test_folder::folder().join(format!("softpresenter-videos-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        Folder(folder)
    }

    fn files(&self) -> Vec<String> {
        std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A picture that stands for a video, its blip filled so and with this beside the link.
fn film(blip: &str, more: &str) -> String {
    format!(
        "<p:pic><p:nvPicPr><p:cNvPr id=\"4\" name=\"Film\"/><p:cNvPicPr/><p:nvPr><a:videoFile r:link=\"rId3\"/>{more}</p:nvPr></p:nvPicPr>\
         <p:blipFill>{blip}</p:blipFill><p:spPr><a:xfrm><a:off x=\"1000000\" y=\"1000000\"/><a:ext cx=\"4000000\" cy=\"2000000\"/></a:xfrm>\
         <a:prstGeom prst=\"rect\"/></p:spPr></p:pic>"
    )
}

/// The timing of a slide with that video: the first step's conditions, the effect's kind and wait,
/// and what is said of the video and of its going round.
fn timing(first: &str, effect: &str, wait: &str, video: &str, time: &str) -> String {
    format!(
        "<p:timing><p:tnLst><p:par><p:cTn id=\"1\" nodeType=\"tmRoot\"><p:childTnLst><p:seq><p:cTn id=\"2\" nodeType=\"mainSeq\"><p:childTnLst>\
         <p:par><p:cTn id=\"3\"><p:stCondLst>{first}</p:stCondLst><p:childTnLst><p:par><p:cTn id=\"4\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst><p:childTnLst>\
         <p:par><p:cTn id=\"5\" presetClass=\"mediacall\" nodeType=\"{effect}\"><p:stCondLst><p:cond delay=\"{wait}\"/></p:stCondLst><p:childTnLst>\
         <p:cmd type=\"call\" cmd=\"playFrom(0.0)\"><p:cBhvr><p:cTn id=\"6\" dur=\"5000\"/><p:tgtEl><p:spTgt spid=\"4\"/></p:tgtEl></p:cBhvr></p:cmd>\
         </p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:seq>\
         <p:video {video}><p:cMediaNode vol=\"80000\"><p:cTn id=\"7\" {time}/><p:tgtEl><p:spTgt spid=\"4\"/></p:tgtEl></p:cMediaNode></p:video>\
         </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"
    )
}

fn deck(shape: &str, timing: &str, film: &[u8]) -> Vec<u8> {
    let body = slide("", "", shape).replace("</p:sld>", &format!("{timing}</p:sld>"));
    assert_eq!(body.contains("<p:timing>"), !timing.is_empty());
    frame(
        &[(
            String::new(),
            body,
            vec![("rId2", "image", "../media/image1.png"), ("rId3", "video", "../media/Film.MP4")],
        )],
        vec![("ppt/media/image1.png".to_owned(), picture_bytes()), ("ppt/media/Film.MP4".to_owned(), film.to_vec())],
    )
}

fn read_deck(deck: &[u8], videos: &Videos) -> (Slide, Vec<String>) {
    let mut read = read_with_videos(deck, "Deck.pptx", 300, &mut numbered_saver(), videos, &on).unwrap();
    let mut slide = read.slides.remove(0);
    assert_eq!(slide.objects.remove(0).name, "Background");
    (slide, read.check.pop().map(|(_, why)| why).unwrap_or_default())
}

fn file_of(slide: &Slide) -> &str {
    let [Object { kind: ObjectKind::Image { file, .. }, .. }] = slide.objects.as_slice() else {
        panic!("{:?}", slide.objects)
    };
    file
}

const STILL: &str = "<a:blip r:embed=\"rId2\"/>";
const ROUND: &str = "repeatCount=\"indefinite\"";

#[test]
fn a_video_in_the_file_comes_in_as_a_video_under_a_name_of_ours() {
    let folder = Folder::new();
    let plays = |path: &Path| std::fs::read(path).unwrap() == FILM;
    for blip in [STILL, ""] {
        let deck = deck(&film(blip, ""), &timing(STARTS, "afterEffect", "0", "", ROUND), FILM);
        let videos = Videos::new(&deck, &folder.0, &plays, &on);
        let (slide, check) = read_deck(&deck, &videos);
        let file = file_of(&slide);
        assert_eq!(check, Vec::<String>::new());
        let (id, ending) = file.split_once('.').unwrap();
        assert!(Uuid::parse_str(id).is_ok() && ending == "mp4", "{file}");
        assert_eq!(std::fs::read(folder.0.join(file)).unwrap(), FILM);
        assert_eq!(folder.files(), [file]);
        let place = slide.objects[0].frame.unwrap();
        assert!(place.w > place.h * 1.9 && place.w < place.h * 2.1, "{place:?}");
        videos.delete();
        assert!(folder.files().is_empty());
    }
}

#[test]
fn a_video_that_plays_otherwise_in_the_file_is_marked() {
    let (round, whole) =
        ("a video starts by itself and repeats", "a video plays whole, in its box and at the usual volume");
    let animated = "what comes and goes by animation shows all at once";
    let usual = || timing(STARTS, "afterEffect", "0", "", ROUND);
    let click = "<p:cond delay=\"indefinite\"/>";
    let trimmed = |st: &str| {
        format!(
            "<p:extLst><p:ext uri=\"x\"><p14:media xmlns:p14=\"p14\" r:embed=\"rId3\"><p14:trim st=\"{st}\"/></p14:media></p:ext></p:extLst>"
        )
    };
    let folder = Folder::new();
    for (more, timing, marks) in [
        (String::new(), timing(STARTS, "withEffect", "0", "", ROUND), vec![]),
        (trimmed("0"), usual(), vec![]),
        // Started by a click on the video itself, and plays once.
        (String::new(), String::new(), vec![]),
        (String::new(), timing(click, "clickEffect", "0", "", ROUND), vec![]),
        (String::new(), timing(STARTS, "afterEffect", "2000", "", ROUND), vec![round]),
        (String::new(), timing(STARTS, "afterEffect", "0", "", ""), vec![]),
        // Paused by a step of the show.
        (
            String::new(),
            timing(STARTS, "afterEffect", "0", "", "").replace(
                "<p:video ",
                "<p:cmd cmd=\"togglePause\"><p:cBhvr><p:tgtEl><p:spTgt spid=\"4\"/></p:tgtEl></p:cBhvr></p:cmd><p:video ",
            ),
            vec![round],
        ),
        // Started with its slide, and again by a click.
        (
            String::new(),
            timing(STARTS, "afterEffect", "0", "", "").replace(
                "<p:video ",
                "<p:par><p:cTn nodeType=\"clickEffect\"><p:cmd cmd=\"playFrom(0.0)\"><p:cBhvr><p:tgtEl><p:spTgt spid=\"4\"/></p:tgtEl></p:cBhvr></p:cmd></p:cTn></p:par><p:video ",
            ),
            vec![round],
        ),
        // Back to its start at the end, and gone at the end.
        (String::new(), timing(STARTS, "afterEffect", "0", "", "fill=\"remove\""), vec![round]),
        (
            String::new(),
            timing(STARTS, "afterEffect", "0", "", "").replace("vol=", "showWhenStopped=\"0\" vol="),
            vec![round],
        ),
        (String::new(), timing(STARTS, "afterEffect", "0", "", "repeatCount=\"3000\""), vec![round]),
        (trimmed("1500"), usual(), vec![whole]),
        (String::new(), usual().replace("vol=\"80000\"", "mute=\"1\""), vec![whole]),
        (String::new(), usual().replace("vol=\"80000\"", "vol=\"9000\""), vec![whole]),
        (String::new(), timing(STARTS, "afterEffect", "0", "fullScrn=\"1\"", ROUND), vec![whole]),
        // Said of another shape: this one waits for a click.
        (String::new(), usual().replace("spid=\"4\"", "spid=\"5\"").replace("afterEffect", "clickEffect"), vec![animated]),
        (String::new(), usual().replace("spid=\"4\"", "spid=\"5\""), vec![]),
    ] {
        let deck = deck(&film(STILL, &more), &timing, FILM);
        let (slide, check) = read_deck(&deck, &Videos::new(&deck, &folder.0, &|_| true, &on));
        let Some(ObjectKind::Image { file, .. }) = slide.objects.last().map(|object| &object.kind) else { panic!() };
        assert!(file.ends_with(".mp4"));
        assert_eq!(check, marks, "{more} {timing}");
    }
}

#[test]
fn a_video_that_waits_for_a_click_comes_in_over_its_still_picture_at_one() {
    let folder = Folder::new();
    let read = |shapes: &str, timing: &str| {
        let deck = deck(shapes, timing, FILM);
        read_deck(&deck, &Videos::new(&deck, &folder.0, &|_| true, &on))
    };
    let click = timing("<p:cond delay=\"indefinite\"/>", "clickEffect", "0", "", ROUND);
    let (slide, check) = read(&film(STILL, ""), &click);
    let [still, video] = slide.objects.as_slice() else { panic!("{:?}", slide.objects) };
    let file = |object: &Object| match &object.kind {
        ObjectKind::Image { file, .. } => file.clone(),
        kind => panic!("{kind:?}"),
    };
    assert_eq!((file(still).as_str(), still.build_in, still.frame), ("picture-1.png", None, video.frame));
    assert!(file(video).ends_with(".mp4"));
    assert_eq!((slide.click_steps(), check), (vec![vec![(1, true)]], vec![]));
    assert!(video.build_in.is_some() && video.moments.is_empty(), "written as older versions know it");
    let there = |clicks| slide.built(&sp_model::Theme::builtin(), sp_model::BuildClock::settled(clicks)).0;
    assert_eq!([0, 1].map(|clicks| there(clicks).objects[1].hidden), [true, false]);

    // Something moves along with it: the clicks stay as older versions know them, and that is said.
    let moves = "<p:par><p:cTn presetID=\"42\" presetClass=\"path\" fill=\"hold\" nodeType=\"withEffect\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst>\
        <p:childTnLst><p:animMotion origin=\"layout\" path=\"M 0 0 L 0.1 0\"><p:cBhvr><p:cTn dur=\"2000\" fill=\"hold\"/><p:tgtEl><p:spTgt spid=\"4\"/></p:tgtEl></p:cBhvr></p:animMotion>\
        </p:childTnLst></p:cTn></p:par>";
    let along = click.replacen("<p:par><p:cTn id=\"5\"", &format!("{moves}<p:par><p:cTn id=\"5\""), 1);
    let (slide, check) = read(&film(STILL, ""), &along);
    assert!(slide.objects.iter().all(|object| object.moments.is_empty()));
    assert_eq!(check, ["a move or a change by animation was left out"]);
    // So does one that turns once round and is hidden then.
    let turns = "<p:par><p:cTn presetID=\"8\" presetClass=\"emph\" fill=\"hold\" nodeType=\"withEffect\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst>\
        <p:childTnLst><p:animRot by=\"21600000\"><p:cBhvr><p:cTn dur=\"500\" fill=\"hold\"/><p:tgtEl><p:spTgt spid=\"4\"/></p:tgtEl></p:cBhvr></p:animRot></p:childTnLst>\
        <p:subTnLst><p:set><p:cBhvr><p:cTn dur=\"1\"/><p:tgtEl><p:spTgt spid=\"4\"/></p:tgtEl><p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr>\
        <p:to><p:strVal val=\"hidden\"/></p:to></p:set></p:subTnLst></p:cTn></p:par>";
    let along = click.replacen("<p:par><p:cTn id=\"5\"", &format!("{turns}<p:par><p:cTn id=\"5\""), 1);
    let (slide, check) = read(&film(STILL, ""), &along);
    assert!(slide.objects.iter().all(|object| object.moments.is_empty()));
    assert_eq!(check, ["a move or a change by animation was left out"]);

    // Without a still nothing would be there before the click: it starts with its slide.
    let (slide, check) = read(&film("", ""), &click);
    assert!(slide.click_steps().is_empty() && slide.objects.len() == 1);
    assert_eq!(check, ["a video starts by itself and repeats"]);

    // Something else waits for a click before it, and the video for the one after.
    let other = "<p:par><p:cTn><p:stCondLst><p:cond delay=\"indefinite\"/></p:stCondLst><p:childTnLst>\
        <p:par><p:cTn id=\"8\" presetClass=\"entr\" nodeType=\"clickEffect\"/></p:par></p:childTnLst></p:cTn></p:par>";
    let both = click.replacen(
        "<p:childTnLst><p:par><p:cTn id=\"3\">",
        &format!("<p:childTnLst>{other}<p:par><p:cTn id=\"3\">"),
        1,
    );
    assert_ne!(both, click);
    let (slide, check) = read(&film(STILL, ""), &both);
    let moments = |object: &Object| object.moments.iter().map(|m| (m.click, m.leaves, m.seconds)).collect::<Vec<_>>();
    assert_eq!((moments(&slide.objects[0]), moments(&slide.objects[1])), (vec![], vec![(2, false, 0.0)]));
    assert_eq!((slide.objects[1].build_in, check), (None, vec![]));
}

#[test]
fn a_video_the_file_plays_once_plays_once() {
    let folder = Folder::new();
    for (time, once) in [("", true), (ROUND, false), ("repeatCount=\"3000\"", false)] {
        let deck = deck(&film(STILL, ""), &timing(STARTS, "afterEffect", "0", "", time), FILM);
        let (slide, _) = read_deck(&deck, &Videos::new(&deck, &folder.0, &|_| true, &on));
        assert!(matches!(slide.objects[0].kind, ObjectKind::Image { plays_once, .. } if plays_once == once), "{time}");
        let saved = serde_json::to_string(&slide.objects[0]).unwrap();
        assert_eq!(saved.contains("plays_once"), once, "said only where it is so: {saved}");
        assert_eq!(serde_json::from_str::<Object>(&saved).unwrap(), slide.objects[0]);
    }
}

#[test]
fn videos_started_in_another_order_than_they_lie_in_are_marked() {
    let shapes = |ids: [u32; 2]| ids.map(|id| format!("<p:cNvPr id=\"{id}\"/>")).concat();
    let plays = |id| {
        format!("<p:cTn nodeType=\"clickEffect\"><p:cmd cmd=\"playFrom(0.0)\"><p:spTgt spid=\"{id}\"/></p:cmd></p:cTn>")
    };
    for (order, same) in [([4, 5], true), ([5, 4], false)] {
        // A click on a video itself, which pauses it, is none of the show's; one that goes on with the show is.
        let pauses = "<p:cTn nodeType=\"clickEffect\"><p:cmd cmd=\"togglePause\"/></p:cTn>";
        for (nodes, counted) in [("interactiveSeq", false), ("mainSeq", true)] {
            let more = format!("<p:cTn nodeType=\"{nodes}\">{pauses}</p:cTn>");
            let slide = format!("<p:sld xmlns:p=\"p\">{}{}{}{more}</p:sld>", shapes(order), plays(4), plays(5));
            let alone = clicks_are_the_videos(&Document::parse(&slide).unwrap());
            assert_eq!(alone, same && !counted, "{order:?} {nodes}");
        }
    }
}

/// Ours takes one click for each video that waits for one: where the file has fewer or more, Next would
/// leave the slide too late or too early.
#[test]
fn clicks_that_start_two_videos_or_one_again_are_marked() {
    let step = |kind: &str, id: u32| {
        format!("<p:cTn nodeType=\"{kind}\"><p:cmd cmd=\"playFrom(0.0)\"><p:spTgt spid=\"{id}\"/></p:cmd></p:cTn>")
    };
    let click = |steps: &[String]| {
        format!("<p:cTn><p:stCondLst><p:cond delay=\"indefinite\"/></p:stCondLst>{}</p:cTn>", steps.concat())
    };
    let [own, second, with, after, again] =
        [("clickEffect", 4), ("clickEffect", 5), ("withEffect", 5), ("afterEffect", 5), ("clickEffect", 4)]
            .map(|(kind, id)| step(kind, id));
    for (clicks, alone) in [
        (vec![vec![own.clone()], vec![second]], true),
        (vec![vec![own.clone(), with]], false),
        (vec![vec![own.clone(), after]], false),
        (vec![vec![own], vec![again]], false),
    ] {
        let clicks: String = clicks.iter().map(|steps| click(steps)).collect();
        let shapes = "<p:cNvPr id=\"4\"/><p:cNvPr id=\"5\"/>";
        let slide = format!("<p:sld xmlns:p=\"p\">{shapes}<p:cTn nodeType=\"mainSeq\">{clicks}</p:cTn></p:sld>");
        assert_eq!(clicks_are_the_videos(&Document::parse(&slide).unwrap()), alone, "{clicks}");
    }
}

/// A file may have as many steps, shapes and conditions as fit in a slide. Held each against each, these
/// would take minutes; looked up, a second or two.
#[test]
fn a_slide_with_very_many_steps_is_read_soon() {
    let play =
        |kind: &str| format!("<p:cTn{kind}><p:cmd cmd=\"playFrom(0.0)\"><p:spTgt spid=\"last\"/></p:cmd></p:cTn>");
    let slide = |inside: String| format!("<p:sld xmlns:p=\"p\">{inside}<p:cNvPr id=\"last\"/></p:sld>");
    let clicks = slide("<p:cNvPr id=\"1\"/>".repeat(300_000) + &play(" nodeType=\"clickEffect\"").repeat(60_000));
    let conditions = "<p:cond/>".repeat(300_000);
    let steps = play("").repeat(60_000);
    let waits = slide(format!("<p:cTn><p:stCondLst>{conditions}</p:stCondLst>{steps}</p:cTn>"));
    for slide in [clicks, waits] {
        let options = roxmltree::ParsingOptions { nodes_limit: 1_000_000, ..Default::default() };
        let slide = Document::parse_with_options(&slide, options).unwrap();
        let began = std::time::Instant::now();
        assert!(!clicks_are_the_videos(&slide));
        assert!(began.elapsed() < std::time::Duration::from_secs(20), "{:?}", began.elapsed());
    }
}

#[test]
fn the_clicks_of_a_slide_are_looked_through_once_for_all_its_videos() {
    let folder = Folder::new();
    let click = timing("<p:cond delay=\"indefinite\"/>", "clickEffect", "0", "", ROUND);
    // How much is looked through again, with so many videos and so many more nodes on the slide.
    let again = |videos: usize, more: usize, most: usize| {
        let shapes = film(STILL, "").repeat(videos) + &"<p:x/>".repeat(more);
        let deck = deck(&shapes, &click, FILM);
        let kept = Videos::new(&deck, &folder.0, &|_| true, &on);
        let counts = Counts::new(Amounts { again: most, ..MOST }, &on);
        let read = read_within(&deck, "Deck.pptx", 300, &mut numbered_saver(), Some(&kept), &counts);
        (read.is_ok(), counts.now.get().again)
    };
    let of_more = |videos| again(videos, 1_000, MOST.again).1 - again(videos, 0, MOST.again).1;
    // Once for how each video plays, and once for the clicks.
    assert_eq!([1, 2, 5].map(of_more), [2_000, 3_000, 6_000]);
    assert!(!again(5, 1_000, 5_500).0, "a deck with more to look through than any is refused");
}

#[test]
fn a_video_that_cant_come_in_leaves_its_still_picture_a_mark_and_no_file() {
    let marked = "embedded sound or video didn't come in";
    let folder = Folder::new();
    let usual = timing(STARTS, "afterEffect", "0", "", ROUND);
    let tried = |shape: &str, film: &[u8], how: &dyn Fn(&mut Videos)| {
        let deck = deck(shape, &usual, film);
        let mut videos = Videos::new(&deck, &folder.0, &|_| true, &on);
        how(&mut videos);
        let (slide, check) = read_deck(&deck, &videos);
        assert_eq!((file_of(&slide), check), ("picture-1.png", vec![marked.to_owned()]));
        assert!(folder.files().is_empty(), "{:?}", folder.files());
    };
    let long = [FILM, &vec![7; 3 * PIECE as usize]].concat();
    let shape = film(STILL, "");
    tried(&shape, FILM, &|videos| videos.plays = &|_| false);
    // One under another's name, and sound alone.
    tried(&shape, b"MZ\x90\0\x03\0\0\0\x04\0\0\0\xff\xff", &|_| {});
    tried(&shape, b"\0\0\0\x18ftypM4A \0\0\0\0", &|_| {});
    tried(&shape, &long, &|videos| videos.most[0] = 2 * PIECE);
    tried(&shape, &long, &|videos| videos.most[1] = 2 * PIECE);
    tried(&shape, &long, &|videos| videos.free = &|_| Some(LEFT_FREE + PIECE - 1));
    // Only a part of it is shown.
    tried(&film(&format!("{STILL}<a:srcRect l=\"20000\"/>"), ""), FILM, &|_| {});
    tried(&shape.replace("videoFile", "audioFile"), FILM, &|_| {});
    // A link to no part of the file, as one that leads out of it is.
    tried(&shape.replace("rId3", "rId8"), FILM, &|_| {});
}

#[test]
fn a_video_shown_twice_is_kept_once_and_one_stopped_leaves_nothing() {
    let folder = Folder::new();
    let long = [FILM, &vec![7; 3 * PIECE as usize]].concat();
    let deck = deck(&[film(STILL, ""), film(STILL, "")].concat(), "", &long);
    let videos = Videos::new(&deck, &folder.0, &|_| true, &on);
    // (Each over its still picture.)
    assert_eq!(read_deck(&deck, &videos).0.objects.len(), 4);
    assert_eq!(folder.files().len(), 1);
    videos.delete();

    // Stopped while it is written: some of it is there by then.
    let asked = Cell::new(0);
    let stop = || {
        asked.set(asked.get() + 1);
        folder.files().iter().any(|file| std::fs::metadata(folder.0.join(file)).is_ok_and(|about| about.len() > 0))
    };
    let videos = Videos::new(&deck, &folder.0, &|_| true, &stop);
    assert_eq!(videos.take("ppt/media/film.mp4"), None);
    assert!(asked.get() > 1 && folder.files().is_empty());
}

#[test]
fn what_kind_of_video_it_is_its_bytes_say() {
    for (head, ending) in [
        (b"\0\0\0\x14ftypqt  ".as_slice(), Some("mov")),
        (b"\0\0\0\x14ftypisom", Some("mp4")),
        (b"\0\0\x01\0moov\0\0\0\0", Some("mov")),
        (b"RIFF\0\0\0\0AVI LIST", Some("avi")),
        (b"RIFF\0\0\0\0WAVEfmt ", None),
        (b"\x30\x26\xb2\x75\x8e\x66\xcf\x11\xa6\xd9", Some("wmv")),
        (b"\x1a\x45\xdf\xa3\x01\0", Some("mkv")),
        (b"\0\0\x01\xba\x44", Some("mpg")),
        (b"\0\0\0\x18ftypheic", None),
        (b"ID3\x04", None),
        (b"", None),
    ] {
        assert_eq!(ending_of(head), ending, "{head:?}");
        assert!(ending.is_none_or(|ending| crate::media::is_video(Path::new(&format!("a.{ending}")))));
    }
}
