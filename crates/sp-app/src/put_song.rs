//! The one door for a changed song.
//!
//! Whoever changes a song (the editor, a slide's menu, `sp`, a page, an assistant, Undo, the
//! song's file, a catalog) comes through [`App::put_song`], saying what kind of change it is
//! ([`Kind`]). The door does the same things in the same order each time: it asks whether the
//! change would take away what is being edited at the computer, keeps the step for Undo, puts the
//! song in the show, takes the editor and the slides picked out along with their slides, by id,
//! has the song saved, and has its pictures and the screens drawn again. What differs between the
//! kinds is written once, in [`Kind::rules`].

use std::sync::Arc;
use std::time::Instant;

use sp_engine::{Show, SlideRef};
use sp_model::{Presentation, Slide, Uuid};

use crate::App;
use crate::ShowHistory;
use crate::home::{EditStep, HomeState};
use crate::images::Imported;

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
}

/// What the screens do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screens {
    /// They are told, whatever is on them (what comes next may have changed too).
    Told,
    /// A slide of the song on them changes there with Live Edit on, else when it is next shown.
    LiveEdit,
}

/// How a change is kept for Undo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Undo {
    /// As a step of its own.
    Step,
    /// By the editor's draft, while it is open; else as a step of its own.
    Draft,
}

/// When the song's file is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Save {
    Now,
    /// Once the changes pause.
    Soon,
}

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

/// What is left to do once a song is in its place.
#[derive(Debug, Default, PartialEq)]
struct Landed {
    /// The screens are to be told.
    tell_screens: bool,
    /// A slide on the screens shows the change now.
    shown: bool,
    /// The slides whose pictures are to be drawn again.
    pictures: Vec<Uuid>,
}

/// Puts a changed song in its place. Refused, with nothing changed, in words for a reply, when the
/// change comes from elsewhere and would take away what is being edited at the computer.
fn put_in(desk: &mut Desk, change: &Change, who: Who) -> Result<Landed, String> {
    let Some(was) = desk.show.presentations().get(change.at).cloned() else {
        return Err("That song is gone.".to_owned());
    };
    let Change { at, song, kind } = change;
    let at = *at;
    if let (Who::Command, Some(state)) = (who, desk.state.as_deref()) {
        match kind {
            Kind::Words => state.keeps_open_words(at, &was, song)?,
            _ => state.leaves_open_slide(at, &was, Some(song))?,
        }
    }
    let rules = kind.rules();
    let editing = desk.state.as_ref().is_some_and(|state| state.editing.is_some());
    if rules.undo == Undo::Draft && editing {
        // The draft keeps its own steps. Those of the Service view from before the editor opened
        // go, so they can't undo its changes; its own moves and pastes stay.
        desk.history.forget_before(at, desk.edit_mark);
    } else {
        desk.history.remember(at, was.clone());
        if let Some(state) = desk.state.as_mut().filter(|_| editing) {
            state.edit_steps.push(EditStep::Song);
            state.edit_redo.clear();
        }
    }
    let live_edit = desk.state.as_ref().is_some_and(|state| state.live_edit);
    let (changes, tell_screens) = match rules.screens {
        Screens::LiveEdit => {
            let changes = desk.show.edit_presentation(at, song.clone(), live_edit);
            (changes, changes.slides)
        }
        Screens::Told => (desk.show.put_presentation(at, song.clone()), true),
    };
    if let Some(state) = desk.state.as_mut().filter(|_| rules.undo != Undo::Draft) {
        if *kind == Kind::Words {
            state.picks_keep_words(at, &was, song);
        }
        state.slides_follow_song(&was, desk.show, at);
    }
    Ok(Landed { tell_screens, shown: changes.slides, pictures: changed_pictures(&was, song) })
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
        let mut desk = Desk { show: &mut self.show, history: &mut self.history, state, edit_mark: self.edit_mark };
        let landed = put_in(&mut desk, change, who)?;
        let at = change.at;
        if !self.unsaved.contains(&at) {
            self.unsaved.push(at);
        }
        match change.kind.rules().save {
            Save::Now => self.save_unsaved(),
            Save::Soon => self.unsaved_since = Some(Instant::now()),
        }
        if let Some(running) = self.running.as_mut() {
            running.thumbs.song_changed(landed.pictures);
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
        let mut desk = Desk { show: &mut self.show, history: &mut self.history, state, edit_mark: self.edit_mark };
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
