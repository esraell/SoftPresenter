use sp_engine::Command;
use sp_model::{Object, Shape, parse_song_text};

use super::*;
use crate::editor::EditDraft;

/// Harbour (a verse of three slides, a chorus of two) and Lantern (one slide).
struct Bench {
    show: Show,
    history: ShowHistory,
    state: HomeState,
}

const HARBOUR: usize = 0;
const LANTERN: usize = 1;

impl Bench {
    fn new() -> Bench {
        let harbour = "[Verse 1]\nOne\n\nTwo\n\nThree\n\n[Chorus]\nFour\n\nFive\n";
        let songs = [("Harbour", harbour), ("Lantern", "[Verse 1]\nLight\n")];
        let songs = songs.map(|(title, words)| Arc::new(parse_song_text(title, words)));
        Bench { show: Show::new(songs.to_vec()), history: ShowHistory::default(), state: HomeState::default() }
    }

    /// The editor open on a slide, its first box typed in with some of its words selected.
    fn typing(at: usize, slide: usize) -> Bench {
        let mut bench = Bench::new();
        bench.open(at, slide);
        let draft = bench.draft();
        let words = draft.slide.objects[0].id;
        draft.select_only(Some(words));
        draft.typing = Some(words);
        draft.typing_range = Some((1, 2));
        bench
    }

    fn open(&mut self, at: usize, slide: usize) {
        self.state.editing = EditDraft::of(&self.show, SlideRef { presentation: at, slide });
    }

    fn draft(&mut self) -> &mut EditDraft {
        self.state.editing.as_mut().expect("the editor is open")
    }

    /// What is typed in, picked and selected, and on which slide.
    fn held(&mut self) -> (Uuid, Option<Uuid>, Option<Uuid>, Option<(usize, usize)>) {
        let draft = self.draft();
        (draft.slide.id, draft.typing, draft.selected, draft.typing_range)
    }

    fn song(&self, at: usize) -> Arc<Presentation> {
        self.show.presentations()[at].clone()
    }

    fn id(&self, at: usize, slide: usize) -> SlideId {
        let song = self.song(at);
        SlideId { song: song.id, slide: song.slide(slide).expect("the slide").1.id }
    }

    fn put(&mut self, change: &Change, who: Who) -> Result<Landed, String> {
        let state = Some(&mut self.state);
        put_in(&mut Desk { show: &mut self.show, history: &mut self.history, state, edit_mark: 0 }, change, who)
    }

    /// As `App::put_media_on_slide` does.
    fn media(&mut self, to: SlideId, into: Option<Uuid>, media: &[Imported]) -> MediaPut {
        let state = Some(&mut self.state);
        let mut desk = Desk { show: &mut self.show, history: &mut self.history, state, edit_mark: 0 };
        match media_change(&mut desk, to, into, || media.to_vec()) {
            Ok((made, change)) => {
                change.map(|change| self.put(&change, Who::Here).expect("never refused"));
                MediaPut::Done(made)
            }
            Err(gone) => gone,
        }
    }

    /// Puts pictures on a slide that is there: the ids of the objects they are in.
    fn put_media(&mut self, to: SlideId, into: Option<Uuid>, media: &[Imported]) -> Vec<Uuid> {
        match self.media(to, into, media) {
            MediaPut::Done(made) => made,
            gone => panic!("{gone:?}"),
        }
    }

    /// The names of the pictures on a slide of the song, from the bottom up.
    fn pictures(&self, at: usize, slide: usize) -> Vec<String> {
        let song = self.song(at);
        let objects = &song.slide(slide).expect("the slide").1.objects;
        objects
            .iter()
            .filter(|o| matches!(o.kind, sp_model::ObjectKind::Image { .. }))
            .map(|o| o.name.clone())
            .collect()
    }
}

fn picture(name: &str) -> Imported {
    Imported { file: format!("{name}.png"), name: name.to_owned(), file_name: None, width: 16, height: 9 }
}

#[test]
fn a_picture_goes_on_the_slide_it_was_asked_for_whatever_is_open_now() {
    let mut bench = Bench::typing(HARBOUR, 1);
    let asked = SlideId::open(&bench.show, &bench.state).expect("a song's slide");
    assert_eq!(asked, bench.id(HARBOUR, 1));
    // Meanwhile the first slide goes, and another song's slide is opened and typed in.
    let shorter = bench.song(HARBOUR).without_slide(0).expect("deleted");
    bench.put(&Change::new(HARBOUR, shorter, Kind::Slides), Who::Command).expect("put");
    bench.open(LANTERN, 0);
    let words = bench.draft().slide.objects[0].id;
    bench.draft().typing = Some(words);
    let held = bench.held();
    let before = bench.song(HARBOUR);
    let made = bench.put_media(asked, None, &[picture("Boat"), picture("Pier")]);
    let song = bench.song(HARBOUR);
    let on_it: Vec<Uuid> = song.slide(0).expect("the slide").1.objects.iter().map(|object| object.id).collect();
    assert_eq!(on_it[..2], made, "the ids of the two made, from the bottom up, under the words");
    assert_eq!(bench.pictures(HARBOUR, 0), ["Boat", "Pier"]);
    assert_eq!(bench.pictures(LANTERN, 0), [""; 0]);
    assert_eq!(bench.held(), held, "the typing goes on");
    // One step for Undo takes both.
    let (at, back) = bench.history.step(false, bench.song(HARBOUR)).expect("a step");
    assert_eq!((at, back), (HARBOUR, before));
    // With no editor open.
    bench.state.editing = None;
    bench.put_media(bench.id(LANTERN, 0), None, &[picture("Lamp")]);
    assert_eq!(bench.pictures(LANTERN, 0), ["Lamp"]);
}

#[test]
fn a_picture_for_the_slide_typed_in_goes_in_beside_the_typing() {
    let mut bench = Bench::typing(HARBOUR, 1);
    let held = bench.held();
    let words = held.1.expect("typing");
    bench.draft().slide.objects[0].set_text("Two and");
    let slide = bench.draft().slide.clone();
    let song = bench.song(HARBOUR).with_slide(1, slide).expect("the slide");
    bench.put(&Change::new(HARBOUR, song, Kind::Slide), Who::Here).expect("put");
    let to = bench.id(HARBOUR, 1);
    let made = bench.put_media(to, None, &[picture("Boat")]);
    assert!(made.len() == 1 && bench.draft().slide.objects.iter().any(|object| object.id == made[0]));
    assert_eq!(bench.held(), held, "typed in, picked and selected as before");
    // The editor and the song agree, so the next letter doesn't take the picture off.
    let in_song = bench.song(HARBOUR).slide(1).expect("the slide").1.clone();
    assert_eq!(bench.draft().slide, in_song);
    let text = in_song.objects.iter().find(|object| object.id == words).and_then(|object| object.as_text());
    assert_eq!(text, Some("Two and"));
    assert_eq!(bench.pictures(HARBOUR, 1), ["Boat"]);
    // The editor's own Undo takes the picture alone.
    assert_eq!(bench.state.edit_steps, [EditStep::Slide]);
    assert!(bench.draft().undo());
    assert_eq!(bench.draft().slide.objects.len(), 1);
    assert_eq!(bench.draft().slide.objects[0].as_text(), Some("Two and"));
}

#[test]
fn a_picture_whose_slide_song_or_box_has_gone_changes_nothing_and_isnt_taken() {
    let mut bench = Bench::new();
    let to = bench.id(HARBOUR, 0);
    let untaken = |bench: &mut Bench, to, into, why| {
        let was = bench.song(HARBOUR);
        let state = Some(&mut bench.state);
        let mut desk = Desk { show: &mut bench.show, history: &mut bench.history, state, edit_mark: 0 };
        let answer = media_change(&mut desk, to, into, || panic!("not asked for"));
        assert_eq!(answer.expect_err("refused"), why);
        assert_eq!((bench.song(HARBOUR), bench.history.peek(false)), (was, None));
    };
    let words = bench.song(HARBOUR).slide(0).expect("the slide").1.objects[0].id;
    untaken(&mut bench, to, Some(words), MediaPut::BoxGone);
    untaken(&mut bench, to, Some(Uuid::new_v4()), MediaPut::BoxGone);
    untaken(&mut bench, SlideId { slide: Uuid::new_v4(), ..to }, None, MediaPut::SlideGone);
    untaken(&mut bench, SlideId { song: Uuid::new_v4(), ..to }, None, MediaPut::SlideGone);
    bench.state.removed_songs.push(HARBOUR);
    untaken(&mut bench, to, None, MediaPut::SlideGone);
}

#[test]
fn a_boxs_picture_is_changed_by_id_and_follows_live_edit() {
    let mut bench = Bench::new();
    let to = bench.id(HARBOUR, 0);
    bench.media(to, None, &[picture("Boat")]);
    let find = |bench: &Bench| {
        let song = bench.song(HARBOUR);
        let (_, slide) = song.slide(0).expect("the slide");
        slide.objects.iter().find(|object| object.name == "Boat").cloned().expect("the box")
    };
    let had = find(&bench);
    bench.show.apply(Command::GoTo(SlideRef { presentation: HARBOUR, slide: 0 }));
    assert_eq!(bench.put_media(to, Some(had.id), &[picture("Pier")]), [had.id], "the box's own id");
    let sp_model::ObjectKind::Image { file, .. } = &find(&bench).kind else { panic!("a picture") };
    assert_eq!((file.as_str(), find(&bench).frame), ("Pier.png", had.frame));
    // Live Edit is off: the screens keep the slide as it was.
    let shown = |bench: &Bench| bench.show.live_slide().expect("on screen").1.clone();
    assert!(shown(&bench).objects.contains(&had));
    bench.state.live_edit = true;
    bench.media(to, None, &[picture("Gull")]);
    assert_eq!(shown(&bench), *bench.song(HARBOUR).slide(0).expect("the slide").1);
}

#[test]
fn a_command_is_told_to_wait_and_the_operator_never_is() {
    let mut bench = Bench::typing(HARBOUR, 1);
    let held = bench.held();
    let was = bench.song(HARBOUR);
    let gone = Change::new(HARBOUR, was.without_slide(1).expect("deleted"), Kind::Slides);
    assert!(bench.put(&gone, Who::Command).is_err());
    assert_eq!((bench.song(HARBOUR), bench.history.peek(false), bench.held()), (was.clone(), None, held));
    // An object more, and the slide one place higher: put, with the typing where it was.
    let mut song = was.without_slide(0).expect("deleted");
    song.groups[0].slides[0].objects.push(Object::shape(Shape::Rectangle));
    bench.put(&Change::new(HARBOUR, song, Kind::Slides), Who::Command).expect("put");
    assert_eq!((bench.held(), bench.draft().at.slide, bench.draft().slide.objects.len()), (held, 0, 2));
}

const KINDS: [Kind; 16] = [
    Kind::Objects,
    Kind::Words,
    Kind::Slides,
    Kind::Group,
    Kind::Detail { runs_on: false },
    Kind::Detail { runs_on: true },
    Kind::Order { runs_on: false },
    Kind::Order { runs_on: true },
    Kind::Theme,
    Kind::EditWords,
    Kind::Step,
    Kind::File,
    Kind::Imported,
    Kind::Tidied,
    Kind::Unseen,
    Kind::Update,
];

#[test]
fn whatever_changes_a_song_the_typing_and_the_picks_stay_on_their_slides() {
    for (kind, who) in KINDS.into_iter().flat_map(|kind| [(kind, Who::Here), (kind, Who::Command)]) {
        let mut bench = Bench::typing(HARBOUR, 1);
        let at = |slide| SlideRef { presentation: HARBOUR, slide };
        bench.state.picked_slides = vec![at(1), at(3)];
        bench.state.renaming_group = Some((1, "Refr".to_owned()));
        bench.show.apply(Command::GoTo(at(4)));
        let held = bench.held();
        let live = bench.id(HARBOUR, 4).slide;
        // The first slide goes, and with it every place moves up one.
        let was = bench.song(HARBOUR);
        let fewer = was.without_slide(0).expect("deleted");
        let put = bench.put(&Change::new(HARBOUR, fewer, kind), who);
        if kind == Kind::Update {
            assert!(put.is_err(), "an outside update waits for the editor");
            assert_eq!((bench.song(HARBOUR), bench.held()), (was, held));
            continue;
        }
        put.unwrap_or_else(|why| panic!("{kind:?} {who:?}: {why}"));
        assert_eq!((bench.held(), bench.draft().at), (held, at(0)), "{kind:?} {who:?}");
        let picked = &bench.state.picked_slides;
        assert!(picked.contains(&at(0)) && picked.contains(&at(2)), "{kind:?} {who:?}: {picked:?}");
        // The last slide was on screen, and still is, though there are fewer places now.
        assert_eq!(bench.show.live(), Some(at(3)), "{kind:?} {who:?}");
        assert_eq!(bench.show.live_slide().expect("on screen").1.id, live, "{kind:?} {who:?}");
        assert_eq!(bench.state.renaming_group, Some((1, "Refr".to_owned())), "{kind:?} {who:?}");
    }
}

#[test]
fn a_group_named_at_the_computer_is_followed_and_not_taken_by_a_command() {
    let mut bench = Bench::new();
    bench.open(HARBOUR, 0);
    bench.state.renaming_group = Some((1, "Refr".to_owned()));
    let was = bench.song(HARBOUR);
    let mut without = (*was).clone();
    without.groups.pop();
    assert!(bench.put(&Change::new(HARBOUR, without.clone(), Kind::Slides), Who::Command).is_err());
    assert_eq!(bench.song(HARBOUR), was);
    let mut turned = (*was).clone();
    turned.groups.reverse();
    bench.put(&Change::new(HARBOUR, turned, Kind::Slides), Who::Command).expect("put");
    assert_eq!(bench.state.renaming_group, Some((0, "Refr".to_owned())));
    bench.put(&Change::new(HARBOUR, without, Kind::Slides), Who::Here).expect("put");
    assert_eq!(bench.state.renaming_group, None, "its own group went");
}

#[test]
fn the_slide_after_the_one_deleted_at_the_computer_opens() {
    let mut bench = Bench::typing(HARBOUR, 2);
    let next = bench.id(HARBOUR, 3).slide;
    let shorter = bench.song(HARBOUR).without_slide(2).and_then(|song| song.without_slide(0)).expect("deleted");
    bench.put(&Change::new(HARBOUR, shorter, Kind::Slides), Who::Here).expect("the operator's own");
    assert_eq!((bench.draft().slide.id, bench.draft().at.slide, bench.draft().typing), (next, 1, None));
}

#[test]
fn a_drag_is_one_step_and_takes_its_place_in_the_editors_order() {
    let mut bench = Bench::new();
    let was = bench.song(HARBOUR);
    let titled = |bench: &mut Bench, title: &str, runs_on| {
        let song = Presentation { title: title.to_owned(), ..(*bench.song(HARBOUR)).clone() };
        bench.put(&Change::new(HARBOUR, song, Kind::Detail { runs_on }), Who::Here).expect("put");
    };
    for title in ["Harbour a", "Harbour ab", "Harbour abc"] {
        titled(&mut bench, title, true);
    }
    assert_eq!(bench.history.step(false, bench.song(HARBOUR)), Some((HARBOUR, was)), "one step for all three");
    // With the editor open, one that comes after typing is a step of its own.
    bench.open(HARBOUR, 0);
    titled(&mut bench, "River", true);
    assert_eq!(bench.state.edit_steps, [EditStep::Song]);
    titled(&mut bench, "River b", true);
    assert_eq!(bench.state.edit_steps, [EditStep::Song]);
    bench.state.edit_steps.push(EditStep::Slide);
    titled(&mut bench, "River bend", true);
    assert_eq!(bench.state.edit_steps, [EditStep::Song, EditStep::Slide, EditStep::Song]);
}

#[test]
fn a_step_taken_from_outside_the_editor_leaves_its_order_and_waits_like_any_change() {
    let mut bench = Bench::typing(HARBOUR, 1);
    let was = bench.song(HARBOUR);
    let looping = Presentation { loops: true, ..(*was).clone() };
    bench.put(&Change::new(HARBOUR, looping.clone(), Kind::Slides), Who::Command).expect("put");
    assert_eq!(bench.state.edit_steps, [EditStep::Song]);
    let (at, back) = bench.history.step(false, bench.song(HARBOUR)).expect("a step");
    bench.put(&Change::new(at, back, Kind::Step), Who::Command).expect("put");
    assert_eq!((bench.song(HARBOUR), bench.state.edit_steps.len()), (was.clone(), 0));
    // One that would take the slide typed in waits.
    let gone = was.without_slide(1).expect("deleted");
    assert!(bench.put(&Change::new(HARBOUR, gone, Kind::Step), Who::Command).is_err());
}

#[test]
fn a_songs_steps_go_when_its_file_is_read_and_a_song_as_it_was_changes_nothing() {
    let mut bench = Bench::new();
    let was = bench.song(HARBOUR);
    let looping = Presentation { loops: true, ..(*was).clone() };
    bench.put(&Change::new(HARBOUR, looping.clone(), Kind::Order { runs_on: false }), Who::Here).expect("put");
    let same = bench.put(&Change::new(HARBOUR, looping, Kind::File), Who::Here);
    assert_eq!((same, bench.history.peek(false)), (Ok(Landed::default()), Some(HARBOUR)));
    bench.put(&Change::new(HARBOUR, was, Kind::File), Who::Here).expect("put");
    assert_eq!(bench.history.peek(false), None, "Undo would put back what the file replaced");
}

#[test]
fn edit_words_brings_the_editor_along_and_the_screens_wait() {
    let mut bench = Bench::typing(HARBOUR, 1);
    bench.state.live_edit = true;
    bench.show.apply(Command::GoTo(SlideRef { presentation: HARBOUR, slide: 1 }));
    let was = bench.song(HARBOUR);
    let words = sp_model::to_song_text(&was).replace("Two", "Two again");
    let landed = bench.put(&Change::new(HARBOUR, was.reflowed(&words), Kind::EditWords), Who::Here).expect("put");
    assert!(!landed.shown && !landed.tell_screens);
    let now = bench.song(HARBOUR).slide(1).expect("the slide").1.clone();
    assert_ne!(now, *was.slide(1).expect("the slide").1);
    assert_eq!(bench.draft().slide, now, "the next letter keeps the new words");
    assert_eq!(bench.show.live_slide().expect("on screen").1, was.slide(1).expect("the slide").1);
}

#[test]
fn a_group_changed_in_the_editor_with_live_edit_off_leaves_the_screens_alone() {
    // In the editor with Live Edit off the screens keep what they show, so the words changed there
    // and not yet shown stay back. With it on, and from the Service view, they are drawn again.
    for (editing, live_edit, told) in [(true, false, false), (true, true, true), (false, false, true)] {
        let mut bench = Bench::new();
        bench.state.live_edit = live_edit;
        bench.show.apply(Command::GoTo(SlideRef { presentation: HARBOUR, slide: 0 }));
        if editing {
            bench.open(HARBOUR, 0);
        }
        let named = bench.song(HARBOUR).with_group_over(&[1], "Bridge").expect("a group");
        let landed = bench.put(&Change::new(HARBOUR, named, Kind::Group), Who::Here).expect("put");
        assert_eq!(landed.tell_screens, told, "editing {editing}, Live Edit {live_edit}");
    }
}

#[test]
fn only_the_door_can_change_a_song_of_the_apps_show() {
    // `SongShow` can be read as a `Show` and not changed as one: `app.show.replace_presentation(…)`
    // doesn't compile.
    struct Asked<T>(std::marker::PhantomData<T>);
    trait Shut {
        const OPEN: bool = false;
    }
    impl<T> Shut for Asked<T> {}
    #[allow(dead_code)]
    impl<T: std::ops::DerefMut> Asked<T> {
        const OPEN: bool = true;
    }
    const { assert!(Asked::<Box<Show>>::OPEN && !Asked::<SongShow>::OPEN) };
    // Nor in the work beside the songs, but for what the app makes itself.
    let mut show = SongShow::new(Bench::new().show, vec![LANTERN]);
    let other = Arc::new(parse_song_text("Other", "Else"));
    show.beside_songs(|show| show.replace_presentation(LANTERN, other.clone()));
    let past = std::panic::AssertUnwindSafe(|| {
        show.beside_songs(|show| show.replace_presentation(HARBOUR, other));
    });
    assert!(std::panic::catch_unwind(past).is_err());
}
