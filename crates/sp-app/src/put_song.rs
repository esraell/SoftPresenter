//! The one door for a changed song.
//!
//! Whoever changes a song (the editor, a slide's menu, `sp`, a page, an assistant, Undo, the
//! song's file, a catalog) comes through [`App::put_song`], saying what kind of change it is
//! ([`Kind`]). The door does the same things in the same order each time: it asks whether the
//! change would take away what is being edited at the computer, keeps the step for Undo, puts the
//! song in the show, takes the editor and the slides picked out along with their slides, by id,
//! has the song saved, and has its pictures and the screens drawn again. What differs between the
//! kinds is written once, in [`Kind::rules`].

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use sp_engine::{Changes, Command, Show, SlideRef};
use sp_model::{ImageFit, MediaItem, Presentation, Slide, Uuid, VideoSettings};

use crate::App;
use crate::ShowHistory;
use crate::home::{EditStep, HomeState};
use crate::images::Imported;

/// The show as the app holds it. It can be read as any [`Show`], and what is on, the media bin and
/// new songs go in by the ways below; a song in it is changed only by [`App::put_song`], as
/// nothing here gives the songs out to be changed.
pub(crate) struct SongShow {
    show: Show,
    /// The places of what the app makes itself (`App::app_made`), which are no songs.
    #[cfg_attr(not(debug_assertions), expect(dead_code, reason = "looked at by the check in `beside_songs`"))]
    made: Vec<usize>,
}

impl std::ops::Deref for SongShow {
    type Target = Show;

    fn deref(&self) -> &Show {
        &self.show
    }
}

// There is no `DerefMut`, on purpose: with it any code could put a song in past the door.
impl SongShow {
    pub(crate) fn new(show: Show, made: Vec<usize>) -> SongShow {
        SongShow { show, made }
    }

    pub(crate) fn apply(&mut self, command: Command) -> Changes {
        self.show.apply(command)
    }

    pub(crate) fn add_presentation(&mut self, song: Arc<Presentation>) -> usize {
        self.show.add_presentation(song)
    }

    pub(crate) fn add_media(&mut self, item: MediaItem) -> usize {
        self.show.add_media(item)
    }

    pub(crate) fn set_media_look(&mut self, index: usize, fit: ImageFit, looping: bool) -> Changes {
        self.show.set_media_look(index, fit, looping)
    }

    pub(crate) fn set_media_ndi_source(&mut self, index: usize, source: String, name: String) -> Changes {
        self.show.set_media_ndi_source(index, source, name)
    }

    pub(crate) fn set_media_name(&mut self, id: Uuid, name: String) -> bool {
        self.show.set_media_name(id, name)
    }

    pub(crate) fn set_media_ndi_muted(&mut self, id: Uuid, muted: bool) -> bool {
        self.show.set_media_ndi_muted(id, muted)
    }

    pub(crate) fn set_media_video(&mut self, id: Uuid, video: VideoSettings) -> bool {
        self.show.set_media_video(id, video)
    }

    pub(crate) fn set_media_file(&mut self, index: usize, name: String, path: PathBuf) {
        self.show.set_media_file(index, name, path);
    }

    pub(crate) fn reorder_media(&mut self, order: &[usize]) -> bool {
        self.show.reorder_media(order)
    }

    pub(crate) fn remove_media(&mut self, index: usize) -> Changes {
        self.show.remove_media(index)
    }

    /// For work on the whole show that changes no song: a Bible passage, VoxLive's screens or a
    /// catalog's song put in its place, songs added, and songs let go. One that changes a song after
    /// all stops a test or a development run here.
    pub(crate) fn beside_songs<R>(&mut self, work: impl FnOnce(&mut Show) -> R) -> R {
        #[cfg(debug_assertions)]
        let before = self.show.presentations().to_vec();
        let done = work(&mut self.show);
        #[cfg(debug_assertions)]
        for (at, (was, now)) in before.iter().zip(self.show.presentations()).enumerate() {
            assert!(Arc::ptr_eq(was, now) || self.made.contains(&at), "{} was changed past App::put_song", was.title);
        }
        done
    }
}

/// A song changed: its place among the presentations, how it now is, and what kind of change it is.
#[derive(Clone, Debug)]
pub(crate) struct Change {
    pub at: usize,
    pub song: Arc<Presentation>,
    pub kind: Kind,
}

impl Change {
    pub(crate) fn new(at: usize, song: impl Into<Arc<Presentation>>, kind: Kind) -> Change {
        Change { at, song: song.into(), kind }
    }
}

/// Who asks for a change. The operator's own is never refused; one from elsewhere waits rather
/// than take away what is being edited at the computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Who {
    /// The person at the computer, in the window.
    Here,
    /// `sp`, a page or an assistant.
    Command,
}

/// The kinds of change to a song.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// The slide open in the editor, as its draft has it now; or one slide changed where it is
    /// shown, with no editor open.
    Slide,
    /// Its slides' objects, as the editor changes them.
    Objects,
    /// Its words, replaced as text by a command.
    Words,
    /// Its slides: added, deleted, moved, or something set on them.
    Slides,
    /// Which slides make a group, which by itself changes nothing on the screens.
    Group,
    /// What is kept beside its slides: its title, its details, its transition. `runs_on`: one of
    /// several in a row (a drag), a single step with the one before.
    Detail { runs_on: bool },
    /// The order it is sung in: an arrangement, looping. `runs_on` as for `Detail` (a name typed).
    Order { runs_on: bool },
    /// The theme it is drawn with.
    Theme,
    /// Its words as typed in Edit Words.
    EditWords,
    /// The history's next step taken back, or with `redo` done again. The door takes it off the
    /// history as the song goes in, so one refused is still there to be taken.
    Step { redo: bool },
    /// Its file, read again. It is saved as it is.
    File,
    /// Another version of it brought in, by a song pack or Import as Written.
    Imported,
    /// An outside source's version (the catalog's, TimelyChurch's), which nobody here made. It
    /// waits while the song is open in the Edit view or in Edit Words.
    Update,
    /// Tidied with the rest of the library. The caller saves it, keeping the file as it was, and
    /// tells the screens once for all the songs.
    Tidied,
    /// Nothing anyone sees: a songbook's mark taken off, or the words of a copy just made. The
    /// caller saves it.
    Unseen,
}

/// What the screens do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screens {
    /// They are told, whatever is on them (what comes next may have changed too).
    Told,
    /// They are told when a slide of the song is on them.
    WhenOn,
    /// A slide of the song on them changes there with Live Edit on, else when it is next shown.
    LiveEdit,
    /// As `LiveEdit` while the editor is open, else as `Told`.
    LiveEditing,
    /// A slide of the song on them stays as it is until it is next shown.
    NextShown,
    /// They have nothing new to show, or the caller tells them.
    Quiet,
}

/// How a change is kept for Undo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Undo {
    /// As a step of its own.
    Step,
    /// With the step before, when that was this song's and the same person's; else as its own.
    RunsOn,
    /// By the editor's draft, while it is open; else as a step of its own.
    Draft,
    /// It is the history's own next step (or, with `redo`, the next to do again), taken now.
    Taken { redo: bool },
    /// Not at all, and the song's steps go: they would put back what this replaced.
    Forget,
}

/// When the song's file is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Save {
    Now,
    /// Once the changes pause.
    Soon,
    /// By the caller, if at all.
    Caller,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rules {
    undo: Undo,
    screens: Screens,
    save: Save,
}

impl Kind {
    fn rules(self) -> Rules {
        let (undo, screens, save) = match self {
            Kind::Slide => (Undo::Draft, Screens::LiveEdit, Save::Soon),
            Kind::Objects | Kind::Words => (Undo::Step, Screens::LiveEdit, Save::Now),
            Kind::Slides => (Undo::Step, Screens::Told, Save::Now),
            Kind::Group => (Undo::Step, Screens::LiveEditing, Save::Now),
            Kind::Detail { runs_on: false } => (Undo::Step, Screens::Quiet, Save::Soon),
            Kind::Detail { runs_on: true } => (Undo::RunsOn, Screens::Quiet, Save::Soon),
            Kind::Order { runs_on: false } => (Undo::Step, Screens::WhenOn, Save::Now),
            Kind::Order { runs_on: true } => (Undo::RunsOn, Screens::WhenOn, Save::Soon),
            Kind::Theme | Kind::EditWords => (Undo::Step, Screens::NextShown, Save::Now),
            Kind::Step { redo } => (Undo::Taken { redo }, Screens::WhenOn, Save::Now),
            Kind::File => (Undo::Forget, Screens::WhenOn, Save::Caller),
            Kind::Imported => (Undo::Forget, Screens::WhenOn, Save::Now),
            Kind::Update => (Undo::Forget, Screens::Quiet, Save::Soon),
            Kind::Tidied | Kind::Unseen => (Undo::Forget, Screens::Quiet, Save::Caller),
        };
        Rules { undo, screens, save }
    }
}

/// What the door changes, apart from the app's windows and files.
struct Desk<'a> {
    show: &'a mut Show,
    history: &'a mut ShowHistory,
    state: Option<&'a mut HomeState>,
    /// Where the history was when the editor opened (`App::edit_mark`).
    edit_mark: u64,
}

impl Desk<'_> {
    /// The editor's order of steps loses the songs' steps the history no longer has where the order
    /// has them: taken from outside the editor, or let go. Each goes by its own number, so another
    /// song's stays.
    fn steps_follow_history(&mut self) {
        let Some(state) = self.state.as_mut() else { return };
        for (steps, redo) in [(&mut state.edit_steps, false), (&mut state.edit_redo, true)] {
            steps.retain(
                |step| !matches!(step, EditStep::Song { step, .. } if !self.history.has_song_step(redo, *step)),
            );
        }
    }
}

/// What is left to do once a song is in its place.
#[derive(Debug, Default, PartialEq)]
struct Landed {
    /// The song is another than it was. Not so, nothing was done.
    changed: bool,
    /// It is drawn with another theme.
    theme: bool,
    /// The screens are to be told.
    tell_screens: bool,
    /// A slide on the screens shows the change now.
    shown: bool,
    /// The slides whose pictures are to be drawn again.
    pictures: Vec<Uuid>,
}

/// Puts a changed song in its place. Refused, with nothing changed, in words for a reply, when the
/// change comes from elsewhere and would take away what is being edited at the computer. A song just
/// as it was changes nothing.
fn put_in(desk: &mut Desk, change: &Change, who: Who) -> Result<Landed, String> {
    let Some(was) = desk.show.presentations().get(change.at).cloned() else {
        return Err("That song is gone.".to_owned());
    };
    let Change { at, song, kind } = change;
    let at = *at;
    if *was == **song {
        if let Kind::Step { redo } = *kind {
            desk.history.step(redo, was);
            desk.steps_follow_history();
        }
        return Ok(Landed::default());
    }
    if let Some(state) = desk.state.as_deref() {
        waits(state, at, &was, song, *kind, who)?;
    }
    let rules = kind.rules();
    let editing = desk.state.as_ref().is_some_and(|state| state.editing.is_some());
    // What it runs on from is the last thing done: with the editor open, by the editor's order.
    let last = desk
        .state
        .as_ref()
        .is_none_or(|state| !editing || matches!(state.edit_steps.last(), Some(EditStep::Song { .. })));
    let runs_on = last && desk.history.peek_own() == Some(at);
    match rules.undo {
        // The draft keeps its own steps. Those of the Service view from before the editor opened
        // go, so they can't undo its changes; its own moves and pastes stay.
        Undo::Draft if editing => desk.history.forget_before(at, desk.edit_mark),
        Undo::RunsOn if runs_on => {}
        Undo::Step | Undo::Draft | Undo::RunsOn => {
            let step = desk.history.remember(at, was.clone());
            if let Some(state) = desk.state.as_mut().filter(|_| editing) {
                state.edit_steps.push(EditStep::Song { song: at, step });
                state.edit_redo.clear();
            }
        }
        Undo::Taken { redo } => {
            desk.history.step(redo, was.clone());
        }
        Undo::Forget => desk.history.forget(at),
    }
    let live_edit = desk.state.as_ref().is_some_and(|state| state.live_edit);
    let song = song.clone();
    let changes = match rules.screens {
        Screens::LiveEdit => desk.show.edit_presentation(at, song, live_edit),
        Screens::LiveEditing if editing => desk.show.edit_presentation(at, song, live_edit),
        Screens::NextShown => desk.show.edit_presentation(at, song, false),
        // By the slides' ids alone: a slide its file no longer has comes off the screens.
        _ if *kind == Kind::File => desk.show.replace_presentation_following(at, song),
        _ => desk.show.put_presentation(at, song),
    };
    let tell_screens = match rules.screens {
        Screens::Told => true,
        Screens::Quiet => false,
        Screens::LiveEditing => changes.slides || !editing,
        Screens::WhenOn | Screens::LiveEdit | Screens::NextShown => changes.slides,
    };
    if let Some(state) = desk.state.as_mut().filter(|_| rules.undo != Undo::Draft) {
        follow(state, desk.show, at, &was, *kind, who);
        desk.steps_follow_history();
    }
    let theme = was.theme != change.song.theme;
    let pictures = changed_pictures(&was, &change.song);
    Ok(Landed { changed: true, theme, tell_screens, shown: changes.slides, pictures })
}

/// Whether a change has to wait for the person at the computer, whose own are never refused: it
/// would take away the slide open in the editor, what is typed or picked there, or a group whose
/// name is being typed.
fn waits(
    state: &HomeState,
    at: usize,
    was: &Presentation,
    now: &Presentation,
    kind: Kind,
    who: Who,
) -> Result<(), String> {
    if kind == Kind::Update && state.update_waits(at) {
        return Err(format!("{} is being edited at the computer, so nothing was changed.", was.title));
    }
    if who == Who::Here {
        return Ok(());
    }
    match kind {
        Kind::Words | Kind::File | Kind::Tidied => state.keeps_open_words(at, was, now)?,
        _ => state.leaves_open_slide(at, was, Some(now))?,
    }
    match group_named(state, at, was) {
        Some(group) if !now.groups.iter().any(|now| now.id == group.id) => {
            let refused = format!(
                "The group {} of {} is being renamed at the computer, so nothing was changed.",
                group.name, was.title
            );
            let code = crate::commands::codes::Code::EditingAtComputer;
            crate::control::note_refusal(&refused, code, serde_json::json!({}));
            Err(refused)
        }
        _ => Ok(()),
    }
}

/// The group of the song at `at` whose name is being typed in the Edit view.
fn group_named<'a>(state: &HomeState, at: usize, song: &'a Presentation) -> Option<&'a sp_model::Group> {
    let open = state.editing.as_ref().is_some_and(|open| open.at.presentation == at);
    state.renaming_group.as_ref().filter(|_| open).and_then(|(group, _)| song.groups.get(*group))
}

/// What the window has of a song just put in (`was`: as it was) stays on the same slides, found by
/// their ids: the slides picked out, the one open in the editor with all that is typed there, and
/// the group being renamed. The open slide gone, by the operator's own doing or from the song's
/// file, the one after it opens, or the last.
fn follow(state: &mut HomeState, show: &Show, at: usize, was: &Presentation, kind: Kind, who: Who) {
    let Some(now) = show.presentations().get(at) else { return };
    let named = group_named(state, at, was).map(|group| group.id);
    if let (Some(named), Some((group, _))) = (named, state.renaming_group.as_mut()) {
        match now.groups.iter().position(|now| now.id == named) {
            Some(place) => *group = place,
            None => state.renaming_group = None,
        }
    }
    match kind {
        Kind::File | Kind::Imported | Kind::Update | Kind::Tidied | Kind::Unseen => {
            return state.song_read_again(was, show, at);
        }
        Kind::Step { .. } => state.picks_follow_step(was, show, at, who == Who::Command),
        Kind::Words | Kind::EditWords => {
            state.picks_keep_words(at, was, now);
            state.picks_follow_song(was, show, at);
        }
        _ => state.picks_follow_song(was, show, at),
    }
    if who == Who::Command {
        return state.slides_follow_song(now, show, at);
    }
    let open = state.editing.as_ref().filter(|open| state.theme_edit.is_none() && open.at.presentation == at);
    if let Some((place, id)) = open.map(|open| (open.at, open.slide.id)) {
        let stays: std::collections::HashSet<Uuid> = now.slides().map(|(_, slide)| slide.id).collect();
        let gone = was.slides().enumerate().filter(|(_, (_, slide))| !stays.contains(&slide.id));
        let gone: Vec<usize> = gone.map(|(place, _)| place).collect();
        state.editor_follows_step(show, place, id, crate::home::place_after_deleting(place.slide, &gone));
    }
}

/// The slides of a song whose pictures are drawn again: those changed or new, or all of them when
/// something they all show changed (its theme, its title, its details).
fn changed_pictures(was: &Presentation, now: &Presentation) -> Vec<Uuid> {
    let all = was.theme != now.theme || was.title != now.title || was.copyright != now.copyright;
    let before: std::collections::HashMap<Uuid, &Slide> = was.slides().map(|(_, slide)| (slide.id, slide)).collect();
    let changed = |slide: &Slide| all || before.get(&slide.id).is_none_or(|have| **have != *slide);
    now.slides().map(|(_, slide)| slide).filter(|slide| changed(slide)).map(|slide| slide.id).collect()
}

/// A slide of a song, by ids: the same slide wherever it now is in its song, and whatever is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SlideId {
    pub song: Uuid,
    pub slide: Uuid,
}

impl SlideId {
    /// The slide open in the editor. `None` when that isn't a song's (a prop, a stage layout or a
    /// theme's template).
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "for pictures copied in the background: fix/no-files-on-window-1.1")
    )]
    pub(crate) fn open(show: &Show, state: &HomeState) -> Option<SlideId> {
        let open = state.editing.as_ref().filter(|_| state.theme_edit.is_none())?;
        let song = show.presentations().get(open.at.presentation)?;
        Some(SlideId { song: song.id, slide: open.slide.id })
    }

    /// Where it is now: its song (not a deleted one) and its place there.
    fn place(self, show: &Show, state: Option<&HomeState>) -> Option<SlideRef> {
        let deleted = |at: usize| state.is_some_and(|state| state.removed_songs.contains(&at));
        let songs = show.presentations().iter().enumerate();
        songs
            .filter(|(at, song)| song.id == self.song && !deleted(*at))
            .find_map(|(at, song)| song.place_of_slide(self.slide, 0).map(|slide| SlideRef { presentation: at, slide }))
    }
}

/// What came of [`App::put_media_on_slide`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(test), expect(dead_code, reason = "for pictures copied in the background: fix/no-files-on-window-1.1"))]
pub(crate) enum MediaPut {
    /// It is on the slide: the ids of the objects made, from the bottom up; for a picture put in a
    /// box, the box's own id. None of them is picked in the editor.
    Done(Vec<Uuid>),
    /// The song or the slide isn't there any more: nothing was changed.
    SlideGone,
    /// The slide is there, but not the picture box whose picture it was to be: nothing was changed.
    BoxGone,
}

/// The change that puts `media` on the slide `to` ([`App::put_media_on_slide`]). A slide open in the
/// editor has it in its draft already when this returns; the song is still to be put.
#[cfg_attr(not(test), expect(dead_code, reason = "for pictures copied in the background: fix/no-files-on-window-1.1"))]
fn media_change(
    desk: &mut Desk,
    to: SlideId,
    into: Option<Uuid>,
    media: impl FnOnce() -> Vec<Imported>,
) -> Result<(Vec<Uuid>, Option<Change>), MediaPut> {
    let at = to.place(desk.show, desk.state.as_deref()).ok_or(MediaPut::SlideGone)?;
    let song = desk.show.presentations().get(at.presentation).cloned().ok_or(MediaPut::SlideGone)?;
    let open = desk
        .state
        .as_mut()
        .filter(|state| state.theme_edit.is_none())
        .and_then(|state| state.editing.as_mut().map(|draft| (draft, &mut state.edit_steps, &mut state.edit_redo)))
        .filter(|(draft, ..)| draft.at.presentation == at.presentation && draft.slide.id == to.slide);
    let mut slide = match &open {
        Some((draft, ..)) => draft.slide.clone(),
        None => song.slide(at.slide).map(|(_, slide)| slide.clone()).ok_or(MediaPut::SlideGone)?,
    };
    let before = slide.clone();
    let on_it: Vec<Uuid> = match into {
        None => media().iter().map(|picture| crate::editor::put_picture(&mut slide, picture)).collect(),
        Some(id) if crate::editor::is_picture_box(&slide, id) => {
            let given = media();
            let picture = given.first();
            picture.map(|picture| crate::editor::change_picture(&mut slide, id, picture));
            picture.map(|_| id).into_iter().collect()
        }
        Some(_) => return Err(MediaPut::BoxGone),
    };
    if slide == before {
        return Ok((on_it, None));
    }
    // In the editor it is a step of the draft's own, by itself. What is picked, typed or dragged
    // there goes on as it was: all of it goes by the objects' ids.
    let kind = match open {
        Some((draft, steps, redo)) => {
            let depth = draft.undo_depth();
            draft.record();
            draft.break_run();
            draft.slide = slide.clone();
            if draft.undo_depth() > depth {
                steps.push(EditStep::Slide);
            }
            redo.clear();
            desk.history.clear_redo();
            Kind::Slide
        }
        None => Kind::Objects,
    };
    Ok((on_it, song.with_slide(at.slide, slide).map(|song| Change::new(at.presentation, song, kind))))
}

impl App {
    /// Puts a changed song in its place: the one way a song changes ([`Kind`] says how each kind
    /// goes). True when a slide on the screens shows the change now. Refused, with nothing
    /// changed, in words for a reply, when `who` isn't the operator and the change would take away
    /// what is being edited at the computer.
    pub(crate) fn put_song(&mut self, change: &Change, who: Who) -> Result<bool, String> {
        let state = self.running.as_mut().map(|running| &mut running.home_state);
        let mut desk = Desk { show: &mut self.show.show, history: &mut self.history, state, edit_mark: self.edit_mark };
        let landed = put_in(&mut desk, change, who)?;
        if !landed.changed {
            return Ok(false);
        }
        let (at, save) = (change.at, change.kind.rules().save);
        if save != Save::Caller && !self.unsaved.contains(&at) {
            self.unsaved.push(at);
        }
        match save {
            Save::Now => self.save_unsaved(),
            Save::Soon => self.unsaved_since = Some(Instant::now()),
            Save::Caller => {}
        }
        if let Some(running) = self.running.as_mut() {
            running.thumbs.song_changed(landed.pictures);
            if landed.theme {
                running.canvas_for = None;
            }
            running.home_window.request_redraw();
        }
        if landed.tell_screens {
            self.refresh_output();
        }
        Ok(landed.shown)
    }

    /// Puts in a change of the operator's own ([`App::put_song`]), which is never refused. True when a
    /// slide on the screens shows it now.
    pub(crate) fn put_own_song(&mut self, change: &Change) -> bool {
        self.put_song(change, Who::Here).unwrap_or_default()
    }

    /// Puts pictures or videos on the song's slide they were asked for, whatever is open now: on it
    /// in their order, or, with `into`, the first in place of that box's picture. For media whose
    /// copy ends later than it was asked for (the slide is noted with [`SlideId::open`] then).
    ///
    /// It is one step for Undo, made by whoever the history says makes changes now, and is drawn on
    /// the screens as the editor's changes are (with Live Edit off, when the slide is next shown).
    /// It never has to wait: open in the editor, the slide goes on being typed in, dragged on and
    /// picked from as it was, and what came isn't picked. `media` is called only once the slide (and
    /// the box) is found, so a copy nobody takes can delete itself. [`MediaPut::Done`] says which
    /// objects it is in, for a caller that picks them.
    #[expect(dead_code, reason = "for pictures copied in the background: fix/no-files-on-window-1.1")]
    pub(crate) fn put_media_on_slide(
        &mut self,
        to: SlideId,
        into: Option<Uuid>,
        media: impl FnOnce() -> Vec<Imported>,
    ) -> MediaPut {
        // A change of the editor's not in its song yet goes in first.
        self.take_pending_edit();
        let state = self.running.as_mut().map(|running| &mut running.home_state);
        let mut desk = Desk { show: &mut self.show.show, history: &mut self.history, state, edit_mark: self.edit_mark };
        match media_change(&mut desk, to, into, media) {
            Ok((made, change)) => {
                if let Some(change) = change {
                    self.put_own_song(&change);
                }
                MediaPut::Done(made)
            }
            Err(gone) => gone,
        }
    }
}

/// A change put in by a command with no app round it, for the tests of the commands.
#[cfg(test)]
pub(crate) fn put_by_a_command(show: &mut Show, state: &mut HomeState, change: &Change) -> Result<bool, String> {
    let mut history = ShowHistory::default();
    let mut desk = Desk { show, history: &mut history, state: Some(state), edit_mark: 0 };
    put_in(&mut desk, change, Who::Command).map(|landed| landed.shown)
}

#[cfg(test)]
mod tests;
