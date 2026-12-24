//! What goes on the screens with nobody pressing a key, as things are now: while a slide that goes
//! on after some seconds is up, or a video set to go on at its end. An assistant's edit to one of
//! these things changes what people see a moment later, so Hold refuses it, Live lock asks about it
//! and the rate counts it (`App::changes_whats_up`), as an edit to what is up.
//!
//! It errs on the side of more: every slide of a song that goes on by itself counts as coming, with
//! the macros it runs, and so does each song the playlist goes on into from there. While nothing
//! goes on by itself there is nothing here, and an assistant prepares as it likes.

use std::collections::HashSet;

use sp_model::{Announced, ShowAction, Uuid, VideoEnd};

use crate::running::{self, Here, Stop};

/// The things that come up by themselves.
#[derive(Debug, Default)]
pub(super) struct ByItself {
    /// Songs, by their place in the library.
    pub songs: HashSet<usize>,
    pub messages: HashSet<Uuid>,
    pub props: HashSet<Uuid>,
    pub media_playlists: HashSet<Uuid>,
    /// Macros a slide that comes up runs.
    pub macros: HashSet<Uuid>,
    /// The playlist in front: what comes next is read from it.
    pub playlist: bool,
    /// Words come up, drawn with a theme.
    pub words: bool,
}

/// Something found to come up, whose own effects are still to be followed.
enum Next {
    /// A song, and the item of the playlist in front it is.
    Song(usize, Option<usize>),
    Item(usize),
}

impl crate::App {
    pub(super) fn comes_by_itself(&self) -> ByItself {
        let mut found = ByItself::default();
        let Some(state) = self.running.as_ref().map(|running| &running.home_state) else { return found };
        let (stops, _) = self.playlist_stops();
        let mut todo = Vec::new();
        let goes_on = |slide: &sp_model::Slide| slide.enabled && slide.advance.is_some_and(|seconds| seconds > 0.0);
        if let Some(live) = self.show.live()
            && self.show.live_slide().is_some_and(|(_, slide)| goes_on(slide))
        {
            let item = match self.cursor_item(&stops) {
                Here::Item(item) => Some(item),
                _ => None,
            };
            todo.push(Next::Song(live.presentation, item));
        }
        // A video set to go on does at its end what Next would do then.
        let ends_in_next =
            self.show.live_media().and_then(|at| self.show.media().get(at)).is_some_and(|item| {
                crate::media::is_video(&item.path) && self.media_end_action(item) == VideoEnd::Next
            });
        if ends_in_next && !self.end_only_takes_off() {
            match self.decide_step(true, None, false) {
                Some(running::Do::Show(sp_engine::Command::Next)) => {
                    let within = self.show.next_on_screen().or_else(|| self.show.live());
                    let item = match self.cursor_item(&stops) {
                        Here::Item(item) => Some(item),
                        _ => None,
                    };
                    todo.extend(within.map(|at| Next::Song(at.presentation, item)));
                    // Past the song's end the playlist says what is next, or that nothing is.
                    if state.continuous && item.is_some() && self.show.upcoming().is_none() {
                        found.playlist = true;
                        todo.extend(self.goes_on_into().map(|(item, _)| Next::Item(item)));
                    }
                }
                Some(running::Do::Start { item, .. }) => {
                    found.playlist = true;
                    todo.push(Next::Item(item));
                }
                // Nothing comes next as the playlist is; an item added would.
                _ => found.playlist = true,
            }
        }
        while let Some(next) = todo.pop() {
            match next {
                Next::Item(item) => match stops.get(item) {
                    Some(Stop::Song { at, .. }) => todo.push(Next::Song(*at, Some(item))),
                    Some(Stop::Passage) => found.words = true,
                    Some(Stop::MediaPlaylist(_)) => {
                        if let Some(crate::service::Item::MediaPlaylist { id, .. }) =
                            state.services.front().items.get(item)
                        {
                            found.media_playlists.insert(*id);
                        }
                    }
                    // A picture or a video: an edit to one always counts.
                    _ => {}
                },
                Next::Song(at, item) => {
                    let Some(song) = self.show.presentations().get(at) else { continue };
                    if !found.songs.insert(at) {
                        continue;
                    }
                    found.words = true;
                    let slides = || song.slides().map(|(_, slide)| slide).filter(|slide| slide.enabled);
                    for slide in slides() {
                        found.macros.extend(slide.macros.iter().copied());
                        for step in crate::macros::slide_does(slide, &state.macros, true, |_| false) {
                            self.step_brings(&step, &stops, &mut found, &mut todo);
                        }
                    }
                    if let Some(item) = item
                        && state.continuous
                        && !song.loops
                        && slides().any(goes_on)
                    {
                        found.playlist = true;
                        todo.extend(running::go_on(&stops, Here::Item(item), true).map(Next::Item));
                    }
                }
            }
        }
        found
    }

    /// What a step of a slide, or of a macro it runs, brings up.
    fn step_brings(&self, step: &ShowAction, stops: &[Stop], found: &mut ByItself, todo: &mut Vec<Next>) {
        let Some(state) = self.running.as_ref().map(|running| &running.home_state) else { return };
        match step {
            ShowAction::Message { id, show: true } => {
                found.messages.insert(*id);
            }
            ShowAction::Prop { id, show: true } => {
                found.props.insert(*id);
            }
            ShowAction::Announce { what: Announced::MediaPlaylist { id } } => {
                found.media_playlists.insert(*id);
            }
            ShowAction::Song { .. } | ShowAction::Announce { what: Announced::Song { .. } } => {
                if let Some(at) = crate::macros::step_song(&self.show, state, step) {
                    let item = stops.iter().position(|stop| matches!(stop, Stop::Song { at: one, .. } if *one == at));
                    todo.push(Next::Song(at, item));
                }
            }
            // What only takes off brings nothing up; a timer, a picture, a video and a version
            // always count where they are edited.
            ShowAction::Message { show: false, .. }
            | ShowAction::Prop { show: false, .. }
            | ShowAction::Announce { what: Announced::Media { .. } }
            | ShowAction::Media { .. }
            | ShowAction::Timer { .. }
            | ShowAction::Clear { .. }
            | ShowAction::Audience { .. }
            | ShowAction::Version { .. }
            | ShowAction::CanvaSync => {}
        }
    }
}
