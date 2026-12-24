//! A song's words changed as text: what each slide keeps, and the slides the text doesn't show.

use super::*;
use crate::{Object, parse_song_text, to_song_text};

fn picture(name: &str) -> Slide {
    Slide::new(vec![Object::image(name.to_owned(), name.to_owned(), 1920, 1080)])
}

/// The song `text` writes, each slide with a picture, a label, notes, a macro, a hot key and a time
/// of its own, and every second one disabled.
fn dressed(text: &str) -> Presentation {
    let mut song = parse_song_text("Song", text);
    for (at, slide) in song.groups.iter_mut().flat_map(|group| &mut group.slides).enumerate() {
        slide.objects.push(Object::image(format!("{at}.png"), format!("{at}.png"), 1920, 1080));
        slide.label = Some(format!("Label {at}"));
        slide.notes = Some(format!("Note {at}"));
        slide.macros = vec![Uuid::new_v4()];
        slide.hot_key = char::from_digit(at as u32 % 10, 10);
        slide.advance = Some(at as f32 + 1.0);
        slide.template = Some(Uuid::new_v4());
        slide.enabled = at % 2 == 0;
    }
    song
}

/// Each slide: its words, or the name of its picture when it has none.
fn slides(song: &Presentation) -> Vec<String> {
    let name = |slide: &Slide| slide.objects.first().map(|object| format!("<{}>", object.name)).unwrap_or_default();
    song.slides().map(|(_, s)| s.text_for(&Role::primary()).map_or_else(|| name(s), str::to_owned)).collect()
}

fn slide(song: &Presentation, at: usize) -> &Slide {
    song.slide(at).expect("the slide").1
}

#[test]
fn slides_without_words_stay_between_their_neighbours() {
    let mut song = parse_song_text("Song", "[Verse 1]\nOne\n\nTwo\n\n[Chorus]\nThree\n");
    song.groups[0].slides.insert(1, picture("a"));
    song.groups[1].slides.insert(0, picture("b"));
    song.groups[1].slides.push(picture("c"));
    let edited = song.reflowed("[Verse 1]\nZero\n\nOne\n\nTwo again\n\n[Chorus]\nThree\n");
    assert_eq!(slides(&edited), ["Zero", "One", "<a>", "Two again", "<b>", "Three", "<c>"]);
    assert_eq!(slide(&edited, 2), slide(&song, 1));
    assert_eq!(slide(&edited, 3).id, slide(&song, 2).id);
    // Its neighbour taken out of the words: beside the next one there.
    assert_eq!(slides(&song.reflowed("[Verse 1]\nTwo\n\n[Chorus]\nThree\n")), ["<a>", "Two", "<b>", "Three", "<c>"]);
    // The group named otherwise: the same.
    let renamed = song.reflowed("[Refrain]\nOne\n\nTwo\n\n[Chorus]\nThree\n");
    assert_eq!(slides(&renamed), slides(&song));
    assert_eq!(renamed.groups.len(), 2);
}

#[test]
fn words_typed_in_a_deck_of_pictures_leave_every_picture() {
    let mut deck = parse_song_text("Deck", "[Slides]\nx\n");
    deck.groups[0].slides = (0..40).map(|page| picture(&format!("page {page}"))).collect();
    let typed = deck.reflowed("Welcome");
    assert_eq!((typed.slide_count(), slides(&typed)[40].as_str()), (41, "Welcome"));
    assert_eq!(typed.groups[0], deck.groups[0]);
    // The line changed, then taken out again.
    let changed = typed.reflowed("Good morning");
    assert_eq!((changed.slide_count(), slide(&changed, 40).id), (41, slide(&typed, 40).id));
    assert_eq!(changed.reflowed("").groups, deck.groups);
}

#[test]
fn a_slide_goes_with_its_words_with_all_it_had() {
    let song = dressed("[Verse 1]\nOne\n\n[Verse 2]\nTwo\n\n[Verse 3]\nThree\n\n[Verse 4]\nFour\n");
    // One put in front.
    let more = song.reflowed(&format!("[Intro]\nZero\n\n{}", to_song_text(&song)));
    assert_eq!(more.groups[1..], song.groups);
    assert!(slide(&more, 0).macros.is_empty());
    // One taken out.
    let fewer = song.reflowed("[Verse 2]\nTwo\n\n[Verse 3]\nThree\n\n[Verse 4]\nFour\n");
    assert_eq!(fewer.groups, song.groups[1..]);
    // One moved to the front, one corrected.
    let moved = song.reflowed("[Verse 4]\nFour\n\n[Verse 1]\nOne\n\n[Verse 2]\nTwo indeed\n\n[Verse 3]\nThree\n");
    assert_eq!([&moved.groups[0], &moved.groups[1], &moved.groups[3]], [3, 0, 2].map(|at| &song.groups[at]));
    let mut corrected = slide(&song, 1).clone();
    corrected.set_words("Two indeed", "");
    assert_eq!(*slide(&moved, 2), corrected);
}

#[test]
fn a_chorus_written_twice_keeps_what_each_of_the_two_has() {
    let song = dressed("[Verse 1]\nOne\n\n[Chorus]\nSing now\n\n[Verse 2]\nTwo\n\n[Chorus]\nSing now\n");
    let ids = |song: &Presentation| -> Vec<Uuid> { song.slides().map(|(_, slide)| slide.id).collect() };
    let more = song.reflowed(&format!("[Intro]\nZero\n\n{}", to_song_text(&song)));
    assert_eq!(more.groups[1..], song.groups);
    // Both corrected, a verse put in front as well.
    let text = to_song_text(&song).replace("Sing now", "Sing now, all");
    let corrected = song.reflowed(&format!("[Intro]\nZero\n\n{text}"));
    assert_eq!(ids(&corrected)[1..], ids(&song));
}

#[test]
fn a_translation_given_to_every_slide_leaves_them_the_same_slides() {
    let song = dressed("[Verse 1]\nOne\n\n[Verse 2]\nTwo\n\n[Verse 3]\nThree\n");
    let edited =
        song.reflowed("[Intro]\nZero\n\n[Verse 1]\nOne\n--\nUno\n\n[Verse 2]\nTwo\n--\nDos\n\n[Verse 3]\nThree\n");
    for (at, translation) in [(0, "Uno"), (1, "Dos"), (2, "")] {
        let mut whole = slide(&song, at).clone();
        let now = slide(&edited, at + 1);
        assert_eq!(now.text_for(&Role::translation()).unwrap_or_default(), translation);
        whole.objects.extend(now.objects.iter().find(|object| object.role == Some(Role::translation())).cloned());
        assert_eq!(*now, whole);
    }
}

#[test]
fn a_verse_parted_in_two_is_two_slides_and_only_the_first_does_what_it_did() {
    let song = dressed("[Verse 1]\nOne\nTwo\nThree\nFour\n\n[Verse 2]\nFive\n");
    let edited = song.reflowed("[Intro]\nZero\n\n[Verse 1]\nOne\nTwo\n\nThree\nFour\n\n[Verse 2]\nFive\n");
    assert_eq!(slides(&edited), ["Zero", "One\nTwo", "Three\nFour", "Five"]);
    let (was, first, second) = (slide(&song, 0), slide(&edited, 1), slide(&edited, 2));
    let mut half = was.clone();
    half.set_words("One\nTwo", "");
    assert_eq!(*first, half);
    assert_ne!(second.id, was.id);
    assert!(second.objects.iter().all(|object| was.objects.iter().all(|had| had.id != object.id)));
    assert_eq!(second.objects[1].kind, was.objects[1].kind, "the picture behind it");
    assert_eq!((second.template, second.advance, second.enabled), (was.template, was.advance, was.enabled));
    assert!(second.macros.is_empty() && second.hot_key.is_none() && second.notes.is_none() && second.label.is_none());
    assert_eq!(slide(&edited, 3), slide(&song, 1));
}

#[test]
fn two_slides_made_one_do_what_both_did() {
    let song = dressed("[Verse 1]\nOne\n\nTwo\n\n[Verse 2]\nThree\n");
    let edited = song.reflowed("[Intro]\nZero\n\n[Verse 1]\nOne\nTwo\n\n[Verse 2]\nThree\n");
    assert_eq!(slides(&edited), ["Zero", "One\nTwo", "Three"]);
    let (first, second, now) = (slide(&song, 0), slide(&song, 1), slide(&edited, 1));
    assert_eq!((now.id, now.template, now.hot_key), (first.id, first.template, first.hot_key));
    assert_eq!(now.macros, [first.macros[0], second.macros[0]]);
    assert_eq!(now.notes.as_deref(), Some("Note 0\nNote 1"));
    assert_eq!(slide(&edited, 2), slide(&song, 2));
}

const TWO: &str = "[Verse 1]\nOne\n\nTwo\n";
const JOINED: &str = "[Verse 1]\nOne\nTwo\n";

#[test]
fn two_slides_made_one_are_on_if_either_was() {
    for (first, second) in [(false, true), (true, false), (true, true), (false, false)] {
        let mut song = parse_song_text("Song", TWO);
        for (slide, on) in song.groups[0].slides.iter_mut().zip([first, second]) {
            slide.enabled = on;
        }
        let edited = song.reflowed(JOINED);
        assert_eq!((edited.slide_count(), slide(&edited, 0).enabled), (1, first || second), "{first} {second}");
    }
}

/// What the second of two slides made one had that went, each by itself; and nothing said of what
/// the slide has, or of slides that are not put together.
#[test]
fn two_slides_made_one_say_what_went_of_the_second() {
    let said = |change: &dyn Fn(&mut [Slide])| -> Vec<LeftOut> {
        let mut song = parse_song_text("Song", TWO);
        change(&mut song.groups[0].slides);
        assert!(song.reflowed_saying(&format!("{TWO}\nThree\n")).1.is_empty(), "nothing put together");
        song.reflowed_saying(JOINED).1.into_iter().collect()
    };
    let media = |id: u128| ShowAction::Media { id: Uuid::from_u128(id) };
    let image = || Object::image("a.png".to_owned(), "a.png".to_owned(), 1920, 1080);
    assert_eq!(said(&|_| {}), []);
    assert_eq!(said(&|slides| slides[1].objects.push(image())), [LeftOut::Picture]);
    assert_eq!(said(&|slides| slides.iter_mut().for_each(|slide| slide.objects.push(image()))), [], "the same picture");
    let caption = || Object::text(Role("caption".to_owned()), "Psalm 1".to_owned());
    assert_eq!(said(&|slides| slides[1].objects.push(caption())), [LeftOut::Boxes]);
    assert_eq!(said(&|slides| slides[1].template = Some(Uuid::from_u128(1))), [LeftOut::Look]);
    assert_eq!(said(&|slides| slides[1].objects[0].opacity = 0.5), [LeftOut::Look], "its words' box");
    assert_eq!(said(&|slides| slides.iter_mut().for_each(|slide| slide.objects[0].opacity = 0.5)), []);
    assert_eq!(said(&|slides| slides[1].advance = Some(4.0)), [LeftOut::Timing]);
    assert_eq!(said(&|slides| slides[1].label = Some("Loud".to_owned())), [LeftOut::Label]);
    assert_eq!(said(&|slides| slides[1].transition = Some(crate::Transition::default())), [LeftOut::Transition]);
    // One hot key goes on the slide, one action with a picture too; of two, the second goes.
    assert_eq!(said(&|slides| slides[1].hot_key = Some('B')), []);
    assert_eq!(said(&|slides| (slides[0].hot_key, slides[1].hot_key) = (Some('A'), Some('B'))), [LeftOut::HotKey]);
    assert_eq!(said(&|slides| slides[1].actions.push(media(2))), []);
    let both = |slides: &mut [Slide]| {
        slides[0].actions.push(media(1));
        slides[1].actions.push(media(2));
    };
    assert_eq!(said(&both), [LeftOut::Picture]);
}

#[test]
fn a_group_of_slides_without_words_stays_after_the_group_it_was_after() {
    let mut song = parse_song_text("Song", "[Verse 1]\nOne\n\n[Pictures]\nx\n\n[Verse 2]\nTwo\n");
    song.groups[1].slides = vec![picture("a"), picture("b")];
    assert_eq!(song.reflowed(&to_song_text(&song)), song);
    let moved = song.reflowed("[Verse 2]\nTwo\n\n[Verse 1]\nOne\n");
    assert_eq!(moved.groups, [2, 0, 1].map(|at| song.groups[at].clone()));
}

/// Five hundred slides, each corrected, with one put in front.
#[test]
fn a_long_song_keeps_every_slide_when_all_are_corrected() {
    let text = |last: &str| -> String {
        (0..500).map(|n| format!("[Part {}]\nHarbour {n} wide\nLantern {n} {last}\n\n", n / 5)).collect()
    };
    let song = parse_song_text("Song", &text("bright"));
    let edited = song.reflowed(&format!("[Intro]\nZero\n\n{}", text("low")));
    assert_eq!(edited.slide_count(), 501);
    assert!(edited.slides().skip(1).zip(song.slides()).all(|((_, now), (_, was))| now.id == was.id));
}

/// Numbers that look random and are the same at every run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, most: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % most
    }
}

/// A song of a few groups: slides of words, some said twice, and pictures between them.
fn any_song(dice: &mut Dice) -> Presentation {
    let mut song = dressed("[Verse 1]\nx\n");
    song.groups = (0..1 + dice.below(5))
        .map(|_| {
            let name = ["Verse 1", "Verse 2", "Chorus", "Bridge"][dice.below(4)];
            let words: Vec<String> = (0..1 + dice.below(4)).map(|_| any_words(dice)).collect();
            let mut group = dressed(&format!("[{name}]\n{}\n", words.join("\n\n"))).groups.remove(0);
            for n in 0..dice.below(3) {
                let at = dice.below(group.slides.len() + 1);
                group.slides.insert(at, picture(&format!("{n}")));
            }
            if dice.below(5) == 0 {
                group.slides.retain(|slide| slide.text_for(&Role::primary()).is_none());
            }
            group
        })
        .filter(|group| !group.slides.is_empty())
        .collect();
    song
}

fn any_words(dice: &mut Dice) -> String {
    (0..1 + dice.below(3)).map(|_| format!("line {}", dice.below(40))).collect::<Vec<_>>().join("\n")
}

/// The song's words as a person might have changed them: each piece a heading or a slide's words.
fn any_edit(song: &Presentation, dice: &mut Dice) -> String {
    let text = to_song_text(song).replace("]\n", "]\n\n");
    let mut pieces: Vec<String> = text.split("\n\n").map(|piece| piece.trim().to_owned()).collect();
    for _ in 0..dice.below(6) {
        let at = dice.below(pieces.len());
        match dice.below(6) {
            0 if pieces.len() > 1 => _ = pieces.remove(at),
            1 => pieces.insert(at, any_words(dice)),
            2 => {
                let piece = pieces.remove(at);
                pieces.insert(dice.below(pieces.len() + 1), piece);
            }
            3 if !pieces[at].starts_with('[') => pieces[at].push_str(" more"),
            4 if !pieces[at].starts_with('[') => pieces[at] = pieces[at].replacen('\n', "\n\n", 1),
            _ => {
                let piece = pieces[at].clone();
                pieces.insert(at, piece);
            }
        }
    }
    format!("[Start]\n{}", pieces.join("\n\n"))
}

#[test]
fn whatever_is_edited_no_slide_without_words_is_lost_and_no_id_is_there_twice() {
    let mut dice = Dice(27);
    for round in 0..2000 {
        let song = any_song(&mut dice);
        assert_eq!(song.reflowed(&to_song_text(&song)), song, "round {round}: nothing typed");
        let text = any_edit(&song, &mut dice);
        let edited = song.reflowed(&text);
        let said = format!("round {round}: {:?} given {text:?} is {:?}", slides(&song), slides(&edited));
        let of = |song: &Presentation, words: bool| -> Vec<Slide> {
            song.slides().map(|(_, s)| s).filter(|s| Words::of(s).is_empty() != words).cloned().collect()
        };
        // The words are those typed.
        let words = |slides: &[Slide]| -> Vec<Words> { slides.iter().map(Words::of).collect() };
        let typed = words(&of(&parse_song_text("Song", &text), true));
        let (had, has) = (of(&song, true), of(&edited, true));
        assert_eq!(words(&has), typed, "{said}");
        // Each picture is there once, as it was.
        let sorted = |mut slides: Vec<Slide>| {
            slides.sort_by_key(|slide| slide.id);
            slides
        };
        assert_eq!(sorted(of(&edited, false)), sorted(of(&song, false)), "{said}");
        // Words said once before and after are on the same slide, with all it had.
        for was in &had {
            let mine = Words::of(was);
            let once = |all: &[Slide]| all.iter().filter(|slide| Words::of(slide) == mine).count() == 1;
            if once(&had) && once(&has) {
                assert!(has.contains(was), "{said}");
            }
        }
        let slide_ids = edited.slides().map(|(_, slide)| slide.id);
        let objects = edited.slides().flat_map(|(_, slide)| &slide.objects).map(|object| object.id);
        let ids: Vec<Uuid> = edited.groups.iter().map(|group| group.id).chain(slide_ids).chain(objects).collect();
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len(), "{said}");
        assert!(edited.groups.iter().all(|group| !group.slides.is_empty()), "{said}");
        assert_eq!(edited.reflowed(&to_song_text(&edited)), edited, "{said}, again");
    }
}
