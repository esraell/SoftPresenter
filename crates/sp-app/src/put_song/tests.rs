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
    #[allow(clippy::type_complexity)]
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
    assert_eq!(on_it[on_it.len() - 2..], made, "the ids of the two made, in their order");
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
