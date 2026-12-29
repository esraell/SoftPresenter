//! The show: what is live, which song is selected, and the commands that change it.
//!
//! Headless and deterministic. A [`Command`] goes in; the new state and a [`Changes`] report
//! come out. Nothing here knows about windows or drawing.

use std::sync::Arc;
use std::time::Instant;

use sp_model::{MediaItem, Presentation, Slide, Uuid};

#[cfg(test)]
mod tests;

/// Output is a stack of layers, each cleared on its own. Only `Slides` carries content so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Audio,
    Media,
    Slides,
    Announcements,
    Props,
    Messages,
    Masks,
}

/// A slide, by the index of its presentation in the show and its flat index in that
/// presentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlideRef {
    pub presentation: usize,
    pub slide: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Show another presentation's slides to the operator. Never changes what is live.
    Select(usize),
    GoTo(SlideRef),
    /// The slide at this place in a presentation's play order (see `Presentation::order`), for
    /// a group an arrangement plays more than once.
    GoToStep {
        presentation: usize,
        step: usize,
    },
    /// Show the media item with this index behind the words.
    ShowMedia(usize),
    Next,
    Previous,
    /// The first slide of the selected presentation.
    First,
    /// The last slide of the selected presentation.
    Last,
    Clear(Layer),
    ClearAll,
    /// Takes the live slide's words off the screens. The slide stays live, and its background
    /// with it. Show Again, a click on the slide, or another slide (or build) put on screen brings
    /// the words back; Next or Previous with nowhere to go leaves them hidden; a clear takes the
    /// slide off. First, Last and a GoTo or GoToStep of the live slide bring the words back, like
    /// a click.
    HideWords,
    /// Shows hidden words again. With nothing live, puts back the slide the last clear took off,
    /// if no slide has gone up since and it is still there.
    ShowAgain,
    /// The live slide as it is after its last click, its words with it.
    ShowAll,
    SetOutputEnabled(bool),
}

/// What a command changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// The slide layer shows something different.
    pub slides: bool,
    /// A show command selected the live slide again, even if its contents stayed the same.
    pub reselected: bool,
    /// The media layer shows something different.
    pub media: bool,
    pub selection: bool,
    pub output_enabled: bool,
    /// The live slide went on to another of its builds (or back).
    pub builds: bool,
}

pub struct Show {
    presentations: Vec<Arc<Presentation>>,
    selected: usize,
    live: Option<SlideRef>,
    /// The presentation and slide that were on screen before a deferred edit.
    held_live: Option<(Arc<Presentation>, usize)>,
    cursor: Option<SlideRef>,
    /// Where the cursor is in its presentation's play order. A slide whose group an
    /// arrangement plays twice is at two places; this says which.
    step: Option<usize>,
    /// How many of the live slide's click builds have been set going.
    build_step: usize,
    /// When the last of them was, or the slide went on; and how long the slide then takes to be fully on.
    clicked: Instant,
    comes_on: f32,
    /// See [`Show::build_finished`].
    finished: bool,
    /// The live slide is up without its words; see [`Show::words_hidden`].
    words_hidden: bool,
    /// The slide the last clear took off, as it was, until a slide goes up. The cursor keeps its
    /// place (some edits move it with its slide, others keep the index); its id says whether that
    /// place still holds the slide, so a song or passage put in its place never shows a slide
    /// that was never shown.
    taken_off: Option<Slide>,
    /// The id of the slide the cursor was put on because the one after it, which it was on, was
    /// deleted, until a slide goes up: with nothing on screen, Previous puts that slide on, as it
    /// would have before the other went.
    before_deleted: Option<sp_model::Uuid>,
    media: Vec<MediaItem>,
    live_media: Option<usize>,
    output_enabled: bool,
    /// Changes each time a presentation is added or replaced; see [`Show::version`].
    version: u64,
    /// Changes each time anything of the media list does; see [`Show::media_version`].
    media_version: u64,
}

/// The next number a show's presentations are given when they change, shared by every show so
/// that two shows never give the same number to different songs.
fn next_version() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Show {
    /// Starts with the first presentation selected, nothing live and the output on.
    pub fn new(presentations: Vec<Arc<Presentation>>) -> Show {
        Show {
            presentations,
            selected: 0,
            live: None,
            held_live: None,
            cursor: None,
            step: None,
            build_step: 0,
            clicked: Instant::now(),
            comes_on: 0.0,
            finished: false,
            words_hidden: false,
            taken_off: None,
            before_deleted: None,
            media: Vec::new(),
            live_media: None,
            output_enabled: true,
            version: next_version(),
            media_version: next_version(),
        }
    }

    /// A number that changes whenever a presentation is added or replaced, and only then: a
    /// list worked out from the presentations (titles, words) needs working out again exactly
    /// when this has changed since.
    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn presentations(&self) -> &[Arc<Presentation>] {
        &self.presentations
    }

    /// The presentation chosen, by its place. A place none has once the one chosen was let go of
    /// ([`let_go_of`](Self::let_go_of)) and no other chosen since.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The presentation at `index` was deleted. Its place stays, as the others are known by
    /// theirs, but Next and Previous no longer go on in it, and if it was the one chosen, none is.
    /// A slide of it on screen stays until it is cleared.
    pub fn let_go_of(&mut self, index: usize) {
        if self.selected == index {
            self.selected = usize::MAX;
        }
        let of_it = |at: Option<SlideRef>| at.is_some_and(|at| at.presentation == index);
        if of_it(self.cursor) && !of_it(self.live) {
            self.cursor = None;
            self.step = None;
            self.taken_off = None;
        }
    }

    pub fn live(&self) -> Option<SlideRef> {
        self.live
    }

    /// The live slide is up without its words (Hide the Words). Never true with nothing live.
    pub fn words_hidden(&self) -> bool {
        self.words_hidden
    }

    /// The last slide that was live. Kept after a clear so `Next` can continue from it.
    pub fn cursor(&self) -> Option<SlideRef> {
        self.cursor
    }

    /// How many of the live slide's click builds have been set going.
    pub fn build_step(&self) -> usize {
        self.build_step
    }

    /// The number of click builds the live slide has.
    fn build_steps(&self) -> usize {
        self.live_slide().map_or(0, |(_, slide)| slide.click_steps().len())
    }

    /// True when Next would set another of the live slide's builds going (or show what is still to
    /// come of the last), not change slides.
    pub fn builds_left(&self) -> bool {
        self.live.is_some() && (self.build_step < self.build_steps() || self.still_waits())
    }

    /// Whether what the live slide's clicks so far set going is all there, with nothing to wait for or
    /// to move: it was gone back to or shown again, or Next came while something still waited.
    pub fn build_finished(&self) -> bool {
        self.finished
    }

    /// Until when something of the live slide's last click, or that comes with the slide by itself,
    /// waits for its time; `None` when nothing does.
    pub fn waits_until(&self) -> Option<Instant> {
        let (_, slide) = self.live_slide().filter(|_| !self.finished)?;
        self.after_click(slide, slide.waits(self.build_step))
    }

    /// Until when any of that waits or moves; `None` once all of it is done.
    pub fn moves_until(&self) -> Option<Instant> {
        let (_, slide) = self.live_slide().filter(|_| !self.finished)?;
        self.after_click(slide, slide.lasts(self.build_step))
    }

    /// When any of that next starts, or is done.
    pub fn next_build_change(&self) -> Option<Instant> {
        let (_, slide) = self.live_slide().filter(|_| !self.finished)?;
        let changes = slide.changes_after(self.build_step);
        // (A little after it, so that by then it has.)
        changes.into_iter().filter_map(|after| self.after_click(slide, after + 0.01)).min()
    }

    /// So many seconds after the live slide's last click, or, with none yet, after it is fully on; `None`
    /// when that is over.
    fn after_click(&self, slide: &Slide, seconds: f32) -> Option<Instant> {
        let comes_on = if self.build_step == 0 && slide.starts_by_itself() { self.comes_on } else { 0.0 };
        let after = std::time::Duration::try_from_secs_f32(seconds + comes_on).ok()?;
        self.clicked.checked_add(after).filter(|until| *until > Instant::now())
    }

    /// Where the live slide is in its builds now.
    pub fn build_clock(&self) -> sp_model::BuildClock {
        if self.finished {
            return sp_model::BuildClock::settled(self.build_step);
        }
        let since = self.clicked.elapsed().as_secs_f32();
        // (With a click done, what comes with the slide is there: Next shows it first.)
        let since_on = if self.build_step > 0 { f32::MAX } else { since - self.comes_on };
        let since_on = Some(since_on).filter(|since| *since >= 0.0);
        sp_model::BuildClock { step: self.build_step, since_on, since_step: since }
    }

    /// Whether something the clicks so far set going isn't seen whole yet, or was put on just now.
    fn unfinished(&self) -> bool {
        let Some((_, slide)) = self.live_slide().filter(|_| !self.finished) else { return false };
        self.moves_until().is_some() || (self.build_step == 0 && slide.starts_by_itself())
    }

    fn still_waits(&self) -> bool {
        self.waits_until().is_some()
    }

    /// How long the slide on screen takes to be fully on: what comes by itself starts only then.
    pub fn comes_on_over(&mut self, seconds: f32) {
        self.comes_on = seconds;
    }

    /// So many of the live slide's click builds set going, the last just now, or (`finished`) all there.
    fn at_click(&mut self, clicks: usize, finished: bool) {
        (self.build_step, self.finished, self.clicked) = (clicks, finished, Instant::now());
    }

    /// The show as it would be once `command` had been applied: for working out ahead what a step
    /// puts on screen, with nothing changed. Its media are left out, so it is only for a command
    /// about slides (a step, or going to a slide).
    pub fn after(&self, command: Command) -> Show {
        let mut after = Show {
            presentations: self.presentations.clone(),
            selected: self.selected,
            live: self.live,
            held_live: self.held_live.clone(),
            cursor: self.cursor,
            step: self.step,
            build_step: self.build_step,
            clicked: self.clicked,
            comes_on: self.comes_on,
            finished: self.finished,
            words_hidden: self.words_hidden,
            taken_off: self.taken_off.clone(),
            before_deleted: self.before_deleted,
            media: Vec::new(),
            live_media: None,
            output_enabled: self.output_enabled,
            version: self.version,
            media_version: self.media_version,
        };
        after.apply(command);
        after
    }

    /// Where the cursor is in its presentation's play order, when its place there is known.
    pub fn step(&self) -> Option<usize> {
        self.cursor.and(self.step)
    }

    /// Where the cursor is in its presentation's play order, and how long that order is.
    pub fn position(&self) -> Option<(usize, usize)> {
        let cursor = self.cursor?;
        Some((self.step?, self.order(cursor.presentation).len()))
    }

    /// The slide `Next` would put on screen after the cursor (the live slide, or the last one
    /// live), in the play order; `None` at the end of the song.
    pub fn upcoming(&self) -> Option<SlideRef> {
        let cursor = self.cursor?;
        let (at, step) = self.next_target()?;
        (at != cursor || step != self.step).then_some(at)
    }

    /// The slide `Next` would put on screen, as `apply` does it: the one after the cursor in the
    /// play order (a song that loops goes round), the selected presentation's first with nothing
    /// shown yet, or, after a clear at the end of a song, the slide last on screen again. `None`
    /// when Next would put no slide on: it sets the live slide's next build going instead, or
    /// the slide on screen is the last. With the slide's words hidden, the same slide at another
    /// place in the play order counts, since Next brings the words back.
    pub fn next_on_screen(&self) -> Option<SlideRef> {
        if self.builds_left() {
            return None;
        }
        let (at, step) = self.next_target()?;
        let shown = at.slide < self.slide_count(at.presentation) && self.enabled(at);
        let words_back = self.words_hidden && step != self.step;
        (shown && (self.live != Some(at) || words_back)).then_some(at)
    }

    /// The slide `Previous` would put on screen before the cursor, in the play order; `None`
    /// at the start of the song. A click build to take back doesn't count: see `build_step`.
    pub fn preceding(&self) -> Option<SlideRef> {
        let cursor = self.cursor?;
        let (at, step) = self.previous_target()?;
        (at != cursor || step != self.step || self.after_a_deleted_slide()).then_some(at)
    }

    /// The slide `Previous` would put on screen, as `apply` does it, as [`Show::next_on_screen`]
    /// says Next's: the one before the cursor in the play order. `None` when Previous would put
    /// no slide on: it takes back the live slide's last build instead, or the slide on screen is
    /// the first, or nothing has been shown. With the slide's words hidden, the same slide at
    /// another place in the play order counts, since Previous brings the words back.
    pub fn previous_on_screen(&self) -> Option<SlideRef> {
        if self.live.is_some() && self.build_step > 0 {
            return None;
        }
        let (at, step) = self.previous_target()?;
        let words_back = self.words_hidden && step != self.step;
        (self.can_show(at) && (self.live != Some(at) || words_back)).then_some(at)
    }

    /// The slide `First` (or `Last`, with `last`) puts on screen, as `apply` does it: the
    /// selected presentation's first (or last) slide in its play order that isn't switched off,
    /// the live slide again when it is that one; `None` when it has none.
    pub fn edge_on_screen(&self, last: bool) -> Option<SlideRef> {
        self.edge_of_selected(last).map(|(at, _)| at).filter(|at| self.can_show(*at))
    }

    /// Whether `GoTo` would put this slide on screen: a slide that is there and isn't switched
    /// off.
    pub fn can_show(&self, at: SlideRef) -> bool {
        at.slide < self.slide_count(at.presentation) && self.enabled(at)
    }

    /// A presentation's slides, by their places, in the order they are played.
    fn order(&self, presentation: usize) -> Vec<usize> {
        self.presentations.get(presentation).map_or_else(Vec::new, |song| song.order())
    }

    /// The place of a slide in its presentation's play order: the first place at or after the
    /// cursor's (in the same presentation), otherwise its first place.
    fn step_of(&self, at: SlideRef) -> Option<usize> {
        let order = self.order(at.presentation);
        let from = self.step.filter(|_| self.cursor.is_some_and(|cursor| cursor.presentation == at.presentation));
        let from = from.unwrap_or(0).min(order.len());
        order[from..]
            .iter()
            .position(|slide| *slide == at.slide)
            .map(|offset| from + offset)
            .or_else(|| order.iter().position(|slide| *slide == at.slide))
    }

    pub fn live_slide(&self) -> Option<(&Arc<Presentation>, &Slide)> {
        let (presentation, slide) = self.live_presentation()?;
        let (_, slide) = presentation.slide(slide)?;
        Some((presentation, slide))
    }

    /// The presentation on screen and the live slide's index in that version of it.
    pub fn live_presentation(&self) -> Option<(&Arc<Presentation>, usize)> {
        let at = self.live?;
        match &self.held_live {
            Some((song, slide)) => Some((song, *slide)),
            None => Some((self.presentations.get(at.presentation)?, at.slide)),
        }
    }

    /// The next slide as shown on stage, with any deferred edits still held back.
    pub fn upcoming_slide(&self) -> Option<&Slide> {
        self.upcoming_in(self.held_live.as_ref().map(|(song, _)| song.as_ref()))
    }

    fn upcoming_in<'a>(&'a self, held: Option<&'a Presentation>) -> Option<&'a Slide> {
        let live = self.live?;
        let next = self.upcoming()?;
        let (_, slide) = self.presentations.get(next.presentation)?.slide(next.slide)?;
        if let Some(held) = held.filter(|_| live.presentation == next.presentation) {
            return held.slides().find(|(_, shown)| shown.id == slide.id).map(|(_, shown)| shown);
        }
        Some(slide)
    }

    pub fn output_enabled(&self) -> bool {
        self.output_enabled
    }

    /// The media that can be shown, in the order it was added.
    pub fn media(&self) -> &[MediaItem] {
        &self.media
    }

    /// A number that changes whenever the media list does (an item added, taken out, moved or
    /// changed in any way), and only then: what [`Show::version`] is for the presentations.
    pub fn media_version(&self) -> u64 {
        self.media_version
    }

    /// The index of the media item on screen, if any.
    pub fn live_media(&self) -> Option<usize> {
        self.live_media
    }

    /// Adds a presentation after the others and returns its index. Nothing on screen changes.
    pub fn add_presentation(&mut self, presentation: Arc<Presentation>) -> usize {
        self.presentations.push(presentation);
        self.version = next_version();
        self.presentations.len() - 1
    }

    /// Adds a media item to the end of the list and returns its index. It is not shown.
    pub fn add_media(&mut self, item: MediaItem) -> usize {
        self.media.push(item);
        self.media_version = next_version();
        self.media.len() - 1
    }

    /// Has a new video of this size as it is shown (turned as its file says, its pixels square) shown
    /// whole if it is taller than it is wide: filling the screen would cut off most of its height.
    /// `None` when its fit was chosen already.
    pub fn fit_media_by_shape(&mut self, id: Uuid, (width, height): (u32, u32)) -> Option<Changes> {
        let index = self.media.iter().position(|item| item.id == id && item.fit_by_shape)?;
        let fit = if height > width { sp_model::ImageFit::Fit } else { self.media[index].fit };
        Some(self.set_media_look(index, Some(fit), self.media[index].looping))
    }

    /// Changes how a media item is shown (its fit stays as it is, chosen or not, with `None`). If it is
    /// on screen, the screens show the change.
    pub fn set_media_look(&mut self, index: usize, fit: Option<sp_model::ImageFit>, looping: bool) -> Changes {
        let Some(item) = self.media.get_mut(index) else { return Changes::default() };
        if fit.is_some() && std::mem::take(&mut item.fit_by_shape) {
            self.media_version = next_version();
        }
        let fit = fit.unwrap_or(item.fit);
        if item.fit == fit && item.looping == looping {
            return Changes::default();
        }
        item.fit = fit;
        if item.looping != looping {
            item.video.end_action = Some(sp_model::VideoEnd::from_looping(looping));
            item.looping = looping;
        }
        self.media_version = next_version();
        Changes { media: self.live_media == Some(index), ..Changes::default() }
    }

    /// Chooses a live item's source, leaving its playlist reference and settings intact, but for
    /// one that becomes a phone's or computer's screen: it is new to that, and starts whole.
    pub fn set_media_ndi_source(&mut self, index: usize, source: String, name: String) -> Changes {
        let Some(item) = self.media.get_mut(index) else { return Changes::default() };
        let Some(ndi) = item.ndi.as_mut() else { return Changes::default() };
        if ndi.source.as_ref() == Some(&source) {
            return Changes::default();
        }
        ndi.source = Some(source);
        if ndi.is_airplay() {
            item.fit = ndi.first_fit();
        }
        item.name = name;
        self.media_version = next_version();
        Changes { media: self.live_media == Some(index), ..Changes::default() }
    }

    /// Gives a media item another name. Returns whether it changed.
    pub fn set_media_name(&mut self, id: Uuid, name: String) -> bool {
        let Some(item) = self.media.iter_mut().find(|item| item.id == id) else { return false };
        if item.name == name {
            return false;
        }
        item.name = name;
        self.media_version = next_version();
        true
    }

    /// Saves the sound setting of one NDI media item. Returns whether it changed.
    pub fn set_media_ndi_muted(&mut self, id: Uuid, muted: bool) -> bool {
        let Some(ndi) = self.media.iter_mut().find(|item| item.id == id).and_then(|item| item.ndi.as_mut()) else {
            return false;
        };
        if ndi.muted == muted {
            return false;
        }
        ndi.muted = muted;
        self.media_version = next_version();
        true
    }

    /// Updates the settings of a video without changing the media item on screen.
    pub fn set_media_video(&mut self, id: sp_model::Uuid, video: sp_model::VideoSettings) -> bool {
        let Some(item) = self.media.iter_mut().find(|item| item.id == id) else { return false };
        if item.video == video {
            return false;
        }
        item.video = video;
        if let Some(end) = video.end_action {
            item.looping = end == sp_model::VideoEnd::Loop;
        }
        self.media_version = next_version();
        true
    }

    /// Gives a media item a new file (a new version of it, put in its place), keeping its id and
    /// how it is shown. Nothing on screen changes here: a video playing goes on as it is (the
    /// player is told of the new file, and takes it over at the end of its pass).
    pub fn set_media_file(&mut self, index: usize, name: String, path: std::path::PathBuf) {
        if let Some(item) = self.media.get_mut(index) {
            item.name = name;
            item.path = path;
            self.media_version = next_version();
        }
    }

    /// Puts the media bin in another order: `order` names every item once by the place it has
    /// now, in the order they are to have (anything else changes nothing). What is on screen
    /// stays on screen: only its place changes, so nothing is told to the screens.
    pub fn reorder_media(&mut self, order: &[usize]) -> bool {
        let mut seen = vec![false; self.media.len()];
        let whole = order.len() == self.media.len()
            && order.iter().all(|at| seen.get_mut(*at).is_some_and(|seen| !std::mem::replace(seen, true)));
        if !whole || order.iter().enumerate().all(|(now, was)| now == *was) {
            return false;
        }
        let mut items: Vec<Option<MediaItem>> = std::mem::take(&mut self.media).into_iter().map(Some).collect();
        self.media = order.iter().filter_map(|was| items[*was].take()).collect();
        self.media_version = next_version();
        self.live_media = self.live_media.and_then(|live| order.iter().position(|was| *was == live));
        true
    }

    /// Takes a picture out of the media bin. If it was on screen it is taken off.
    pub fn remove_media(&mut self, index: usize) -> Changes {
        if index >= self.media.len() {
            return Changes::default();
        }
        self.media.remove(index);
        self.media_version = next_version();
        let was = self.live_media;
        self.live_media = match self.live_media {
            Some(live) if live == index => None,
            Some(live) if live > index => Some(live - 1),
            other => other,
        };
        Changes { media: was != self.live_media && self.live_media.is_none(), selection: true, ..Changes::default() }
    }

    /// The first slide of the first group, in the presentation in use, whose name is one of
    /// those given (in lower case). The presentation in use is the one with the slide last on
    /// screen, or the selected one if nothing has been shown.
    /// The slide given this hot key in the presentation the operator is working in, if one has
    /// it and it is not disabled.
    pub fn hot_key_slide(&self, key: char) -> Option<SlideRef> {
        let presentation = self.live.or(self.cursor).map_or(self.selected, |at| at.presentation);
        let song = self.presentations.get(presentation)?;
        let key = key.to_ascii_uppercase();
        let slide = song
            .groups
            .iter()
            .flat_map(|group| &group.slides)
            .position(|one| one.enabled && one.hot_key == Some(key))?;
        Some(SlideRef { presentation, slide })
    }

    pub fn group_start(&self, names: &[&str]) -> Option<SlideRef> {
        let presentation = self.live.or(self.cursor).map_or(self.selected, |at| at.presentation);
        let song = self.presentations.get(presentation)?;
        let mut slide = 0;
        for group in &song.groups {
            // The group's first slide that is not disabled.
            // A part named in the church's own language ("Припев") answers its English key.
            if names.contains(&sp_model::group_name_in_english(&group.name).as_str())
                && let Some(skip) = group.slides.iter().position(|one| one.enabled)
            {
                return Some(SlideRef { presentation, slide: slide + skip });
            }
            slide += group.slides.len();
        }
        None
    }

    /// True when any layer has something on screen.
    pub fn anything_live(&self) -> bool {
        self.live.is_some() || self.live_media.is_some()
    }

    /// Puts an edit into the presentation, keeping the live slide as it was until it is shown
    /// again, unless the operator has switched on Live Edit.
    pub fn edit_presentation(&mut self, index: usize, presentation: Arc<Presentation>, live_edit: bool) -> Changes {
        let mut held = None;
        if let Some(at) = self.live.filter(|at| at.presentation == index) {
            if live_edit {
                held = self.held_live.take();
            } else if self.held_live.is_none() {
                self.held_live = self.presentations.get(index).map(|song| (song.clone(), at.slide));
            }
        }
        let mut changes = self.put_presentation(index, presentation);
        // (Everything at Once may have been switched while it was held.)
        if let Some((was, at)) = held
            && let Some((_, slide)) = was.slide(at)
            && !self.keep_what_is_up(slide)
        {
            self.held_live = Some((was, at));
        }
        if !live_edit && self.live.is_some() {
            changes.slides = false;
        }
        changes
    }

    /// Puts a changed presentation in place, what is live and the cursor staying on their slides by
    /// id ([`Show::replace_presentation_following`]). A version made anew, whose slides all have
    /// ids of their own, keeps them by place ([`Show::replace_presentation`]): no slide in it is
    /// known to be the same.
    pub fn put_presentation(&mut self, index: usize, presentation: Arc<Presentation>) -> Changes {
        if self.presentations.get(index).is_some_and(|now| now.shares_slides(&presentation)) {
            self.replace_presentation_following(index, presentation)
        } else {
            self.replace_presentation(index, presentation)
        }
    }

    /// Puts an edited presentation in place of the one at `index`. A live slide stays live if
    /// the new presentation still has a slide at that position; otherwise the slide layer is
    /// cleared. Reports a slide change when the presentation was the live one.
    pub fn replace_presentation(&mut self, index: usize, presentation: Arc<Presentation>) -> Changes {
        let was = self.cursor_occurrence(index);
        let Some(slot) = self.presentations.get_mut(index) else { return Changes::default() };
        let count = presentation.slide_count();
        *slot = presentation;
        self.version = next_version();
        if self.cursor.is_some_and(|c| c.presentation == index && c.slide >= count) {
            self.cursor = None;
        }
        if let Some(cursor) = self.cursor.filter(|c| c.presentation == index) {
            self.step = self.nth_place(cursor, was);
        }
        match self.live {
            Some(live) if live.presentation == index => {
                if live.slide >= count {
                    self.live = None;
                    self.held_live = None;
                    self.words_hidden = false;
                }
                Changes { slides: true, ..Changes::default() }
            }
            _ => Changes::default(),
        }
    }

    /// Puts another version of a presentation, one that isn't on screen, in place, with the slide
    /// Next goes on from said by whoever knows where it now is (`slide`): neither the place nor
    /// the ids of the old slides say it.
    pub fn replace_presentation_going_on(
        &mut self,
        index: usize,
        presentation: Arc<Presentation>,
        slide: usize,
    ) -> Changes {
        let here = self.cursor.is_some_and(|cursor| cursor.presentation == index);
        let there = slide < presentation.slide_count();
        let changes = self.replace_presentation(index, presentation);
        if here {
            self.cursor = there.then_some(SlideRef { presentation: index, slide });
            self.step = self.cursor.and_then(|cursor| self.nth_place(cursor, None));
        }
        changes
    }

    /// Puts a whole new version of a presentation in place, keeping what is live and the cursor
    /// on the same slides (found by their ids) wherever they now are. A live slide the new
    /// version doesn't have is taken off the screen, and Next then goes on to the slide after it:
    /// the cursor is on the nearest slide played before it that is still there. (With none there,
    /// as in a passage made anew, it is let go.) Reports a slide change when the presentation was
    /// the live one.
    pub fn replace_presentation_following(&mut self, index: usize, presentation: Arc<Presentation>) -> Changes {
        let Some(old) = self.presentations.get(index).cloned() else { return Changes::default() };
        let id_at = |place: Option<SlideRef>| {
            place
                .filter(|here| here.presentation == index)
                .and_then(|here| old.slide(here.slide).map(|(_, slide)| (slide.id, here.slide)))
        };
        let (live_id, cursor_id) = (id_at(self.live), id_at(self.cursor));
        let place_of = |(id, was): (sp_model::Uuid, usize)| presentation.place_of_slide(id, was);
        let (live_at, cursor_at) = (live_id.map(place_of), cursor_id.map(place_of));
        let deleted = cursor_at == Some(None);
        let (cursor_at, was) = match (cursor_at, self.cursor) {
            (Some(None), Some(gone)) => self.kept_before(gone, &old, &presentation).unzip(),
            (found, _) => (found.flatten(), self.cursor_occurrence(index)),
        };
        let words_hidden = self.words_hidden;
        let held_live = self.held_live.clone();
        let was_up = self.live_slide().map(|(_, slide)| slide.clone());
        let changes = self.replace_presentation(index, presentation);
        // Each found again by its id, wherever it now is. (`replace_presentation` goes by place
        // alone, and takes off one past the new end: the last slide when one before it went.)
        match live_at {
            Some(Some(slide)) => {
                self.live = Some(SlideRef { presentation: index, slide });
                self.held_live = held_live;
                self.words_hidden = words_hidden;
            }
            Some(None) => {
                self.live = None;
                self.held_live = None;
                self.words_hidden = false;
            }
            None => {}
        }
        // (As in its file again there may be no click with just that on it. Then it stays on the screens as
        // it was until it is shown anew, as an edit that waits does.)
        if let Some((was, (_, at))) = was_up.zip(live_id)
            && !self.keep_what_is_up(&was)
        {
            self.held_live = Some((old, at));
        }
        if cursor_id.is_some() {
            self.cursor = cursor_at.map(|slide| SlideRef { presentation: index, slide });
            if deleted {
                self.before_deleted = self.cursor.and_then(|at| self.slide_id(at));
            }
        }
        // The cursor's place in the play order, worked out again only when the cursor was in
        // this presentation: one in another (a song on its second chorus while a Bible passage is
        // put in its place) keeps its place, or Next would go back to the slide after the first
        // chorus.
        if cursor_id.is_some() || self.cursor.is_some_and(|c| c.presentation == index) {
            self.step = self.cursor.filter(|c| c.presentation == index).and_then(|cursor| self.nth_place(cursor, was));
        }
        changes
    }

    /// The live slide `was` this one until now: set to come whole meanwhile, or as in its file again,
    /// it goes on from the click that leaves all that is on the screens there.
    /// False, and nothing changed, where something would go off the screens by it.
    fn keep_what_is_up(&mut self, was: &Slide) -> bool {
        let Some((_, now)) = self.live_slide().filter(|(_, now)| now.id == was.id) else { return true };
        if now.all_at_once == was.all_at_once {
            return true;
        }
        let clicks = now.clicks_as_in(was, self.build_step);
        if !now.has_all_of(clicks, was, self.build_step) {
            return false;
        }
        self.at_click(clicks, true);
        true
    }

    /// The nearest slide played before the one at `gone` that `new`, the next version of its
    /// presentation `old`, still has: its place there, and which time it is played (from 0).
    fn kept_before(&self, gone: SlideRef, old: &Presentation, new: &Presentation) -> Option<(usize, usize)> {
        let order = self.order(gone.presentation);
        // A slide the arrangement leaves out has those written before it.
        let before = match self.cursor_step(gone, &order) {
            Some(step) => order[..step].to_vec(),
            None => (0..gone.slide).collect(),
        };
        before.iter().enumerate().rev().find_map(|(step, was)| {
            let slide = new.place_of_slide(old.slide(*was)?.1.id, *was)?;
            Some((slide, before[..step].iter().filter(|played| *played == was).count()))
        })
    }

    /// Which time the cursor's slide is played, counting from 0, in a presentation's play
    /// order: the second chorus is 1. `None` when the cursor isn't in that presentation.
    fn cursor_occurrence(&self, presentation: usize) -> Option<usize> {
        let cursor = self.cursor.filter(|c| c.presentation == presentation)?;
        let order = self.order(presentation);
        let step = self.cursor_step(cursor, &order)?;
        Some(order[..step].iter().filter(|slide| **slide == cursor.slide).count())
    }

    /// The place in the play order where a slide is played for the given time (or its last
    /// time, if it isn't played that often), or its first place if no time is given.
    fn nth_place(&self, at: SlideRef, occurrence: Option<usize>) -> Option<usize> {
        let order = self.order(at.presentation);
        let places: Vec<usize> =
            order.iter().enumerate().filter(|(_, slide)| **slide == at.slide).map(|(step, _)| step).collect();
        places.get(occurrence.unwrap_or(0)).or(places.last()).copied()
    }

    pub fn apply(&mut self, command: Command) -> Changes {
        match command {
            Command::Select(index) => {
                if index < self.presentations.len() && index != self.selected {
                    self.selected = index;
                    return Changes { selection: true, ..Changes::default() };
                }
                Changes::default()
            }
            Command::GoTo(target) => self.go_to(Some((target, None))),
            Command::GoToStep { presentation, step } => {
                let slide = self.order(presentation).get(step).copied();
                self.go_to(slide.map(|slide| (SlideRef { presentation, slide }, Some(step))))
            }
            // A slide with builds waiting for a click sets the next one going first (and shows
            // its words, if they were hidden). Before that, what is still to come of the last one
            // is shown now: it is never passed over unseen.
            Command::Next if self.builds_left() => {
                let waits = self.still_waits();
                self.at_click(self.build_step + usize::from(!waits), waits);
                Changes { builds: true, slides: std::mem::take(&mut self.words_hidden), ..Changes::default() }
            }
            Command::ShowAll if self.builds_left() || self.unfinished() => {
                self.at_click(self.build_steps(), true);
                Changes { builds: true, slides: std::mem::take(&mut self.words_hidden), ..Changes::default() }
            }
            Command::ShowAll => Changes::default(),
            Command::Next => self.step_to(self.next_target()),
            Command::Previous if self.live.is_some() && self.build_step > 0 => {
                self.at_click(self.build_step - 1, true);
                Changes { builds: true, slides: std::mem::take(&mut self.words_hidden), ..Changes::default() }
            }
            // The slide before comes back as it was left, with all its clicks done.
            Command::Previous => {
                let was = self.live;
                // (Cleared at the start of a song, that slide itself goes back on, and isn't one before.)
                let itself = self.cursor.filter(|_| was.is_none() && !self.after_a_deleted_slide());
                let changes = self.step_to(self.previous_target());
                if self.live != was && self.live != itself {
                    self.at_click(self.build_steps(), true);
                }
                changes
            }
            Command::First => self.go_to(self.edge_of_selected(false)),
            Command::Last => self.go_to(self.edge_of_selected(true)),
            Command::ShowMedia(index) => {
                if index < self.media.len() && self.live_media != Some(index) {
                    self.live_media = Some(index);
                    return Changes { media: true, ..Changes::default() };
                }
                Changes::default()
            }
            Command::Clear(Layer::Slides) => Changes { slides: self.take_slide_off(), ..Changes::default() },
            Command::Clear(Layer::Media) => Changes { media: self.live_media.take().is_some(), ..Changes::default() },
            Command::ClearAll => {
                Changes { slides: self.take_slide_off(), media: self.live_media.take().is_some(), ..Changes::default() }
            }
            Command::Clear(_) => Changes::default(),
            Command::HideWords => {
                if self.live.is_none() || self.words_hidden {
                    return Changes::default();
                }
                self.words_hidden = true;
                Changes { slides: true, ..Changes::default() }
            }
            Command::ShowAgain if self.words_hidden => {
                self.words_hidden = false;
                Changes { slides: true, ..Changes::default() }
            }
            Command::ShowAgain => self.show_again(),
            Command::SetOutputEnabled(enabled) => {
                let changed = enabled != self.output_enabled;
                self.output_enabled = enabled;
                Changes { output_enabled: changed, ..Changes::default() }
            }
        }
    }

    fn slide_count(&self, presentation: usize) -> usize {
        self.presentations.get(presentation).map_or(0, |p| p.slide_count())
    }

    /// Makes `target` live if it names a real slide that is not disabled, at the place in the
    /// play order given (or the one found for it). Showing the live slide again takes any
    /// pending edit and brings back hidden words. A slide going up forgets the one a clear took off.
    fn go_to(&mut self, target: Option<(SlideRef, Option<usize>)>) -> Changes {
        let Some((target, step)) = target else {
            return Changes::default();
        };
        if target.slide >= self.slide_count(target.presentation) || !self.enabled(target) {
            return Changes::default();
        }
        let step = step.or_else(|| self.step_of(target));
        self.step = step;
        let unhidden = std::mem::take(&mut self.words_hidden);
        let next_edited =
            self.live == Some(target) && self.held_live.is_some() && self.upcoming_slide() != self.upcoming_in(None);
        let held = self.held_live.take();
        if self.live == Some(target) {
            self.cursor = Some(target);
            let edited = held.as_ref().is_some_and(|(song, at)| {
                let current = &self.presentations[target.presentation];
                song.theme != current.theme
                    || song.slide(*at).map(|(_, slide)| slide) != current.slide(target.slide).map(|(_, slide)| slide)
            });
            if edited {
                if let Some((_, was)) = held.as_ref().and_then(|(song, at)| song.slide(*at)) {
                    // Asked for anew it is shown as it is now, from its first click if no other has all that was up.
                    if !self.keep_what_is_up(was) {
                        self.at_click(0, false);
                    }
                }
                self.build_step = self.build_step.min(self.build_steps());
            }
            return Changes { slides: unhidden || edited || next_edited, reselected: true, ..Changes::default() };
        }
        self.live = Some(target);
        self.cursor = Some(target);
        self.at_click(0, false);
        self.taken_off = None;
        self.before_deleted = None;
        Changes { slides: true, ..Changes::default() }
    }

    /// Takes the live slide off the screen (its words hidden or not), and keeps its id for Show
    /// Again. True when there was one; a clear with nothing up keeps the last one taken off.
    fn take_slide_off(&mut self) -> bool {
        self.words_hidden = false;
        // (As it is on the screens, also one whose edit waits: its click is one of that slide.)
        let shown = self.live_slide().map(|(_, slide)| slide.clone());
        let Some(off) = self.live.take() else { return false };
        self.held_live = None;
        self.taken_off = self.slide_id(off).zip(shown).map(|(id, shown)| Slide { id, ..shown });
        true
    }

    /// Next or Previous to `target`, as `go_to`, except that with nowhere to go (the item's end:
    /// the slide on screen at the same place in the play order, as `upcoming` and `preceding`
    /// say) hidden words stay hidden and nothing changes on screen: a stray Next, or a timer's,
    /// never brings back the last verse. The same slide at another place (a chorus sung again)
    /// is somewhere to go, and shows its words as they were. Pending edits wait for an explicit
    /// reselection or for the slide to go on screen anew.
    fn step_to(&mut self, target: Option<(SlideRef, Option<usize>)>) -> Changes {
        if let Some((at, step)) = target.filter(|(at, _)| self.live == Some(*at)) {
            if step == self.step || !self.enabled(at) {
                return Changes::default();
            }
            self.step = step.or_else(|| self.step_of(at));
            return Changes { slides: std::mem::take(&mut self.words_hidden), ..Changes::default() };
        }
        self.go_to(target)
    }

    /// Puts back the slide the last clear took off, at the cursor's place, if that place still
    /// holds it and it can be shown, at the click it was at; otherwise nothing, and it is forgotten
    /// either way. Next then carries on from it.
    fn show_again(&mut self) -> Changes {
        let back = self.shown_again();
        let Some(was) = self.taken_off.take() else { return Changes::default() };
        let clicks = self.build_step;
        let changes = self.go_to(back.map(|at| (at, None)));
        if changes.slides {
            self.at_click(clicks, true);
            if self.keep_what_is_up(&was) {
                self.build_step = self.build_step.min(self.build_steps());
            } else {
                self.at_click(0, false);
            }
        }
        changes
    }

    /// The slide Show Again would put on now, nothing changed: the one on screen, its words
    /// hidden, or else the one the last clear took off, if its place still holds it.
    pub fn shown_again(&self) -> Option<SlideRef> {
        if self.words_hidden {
            return self.live;
        }
        let id = self.taken_off.as_ref()?.id;
        self.cursor.filter(|at| self.live.is_none() && self.slide_id(*at) == Some(id) && self.enabled(*at))
    }

    /// The id of the slide at a place, if there is one.
    fn slide_id(&self, at: SlideRef) -> Option<sp_model::Uuid> {
        self.presentations.get(at.presentation)?.slide(at.slide).map(|(_, slide)| slide.id)
    }

    /// False for a slide that has been disabled: it stays in its song but is never shown.
    fn enabled(&self, at: SlideRef) -> bool {
        self.presentations
            .get(at.presentation)
            .and_then(|song| song.slide(at.slide))
            .is_some_and(|(_, slide)| slide.enabled)
    }

    /// Where the cursor is in its play order: its step if that still names its slide,
    /// otherwise the first place the slide is played.
    fn cursor_step(&self, cursor: SlideRef, order: &[usize]) -> Option<usize> {
        self.step
            .filter(|step| order.get(*step) == Some(&cursor.slide))
            .or_else(|| order.iter().position(|slide| *slide == cursor.slide))
    }

    /// The next slide in the play order after the cursor that is not disabled, with its place.
    /// At the end of the song it stays where it is, so after a clear the last slide can be
    /// shown again. A cursor on a slide the arrangement leaves out goes on as written.
    fn next_target(&self) -> Option<(SlideRef, Option<usize>)> {
        let Some(cursor) = self.cursor else { return self.edge_of_selected(false) };
        let order = self.order(cursor.presentation);
        // A song that loops goes back to its first slide after its last.
        let looped = self
            .presentations
            .get(cursor.presentation)
            .filter(|song| song.loops)
            .and_then(|_| {
                (0..order.len())
                    .map(|step| (SlideRef { slide: order[step], ..cursor }, Some(step)))
                    .find(|(at, _)| self.enabled(*at))
            })
            .filter(|(_, step)| *step != self.step);
        let stay = looped.or(Some((cursor, self.step)));
        match self.cursor_step(cursor, &order) {
            Some(here) => (here + 1..order.len())
                .map(|step| (SlideRef { slide: order[step], ..cursor }, Some(step)))
                .find(|(at, _)| self.enabled(*at))
                .or(stay),
            None => (cursor.slide + 1..self.slide_count(cursor.presentation))
                .map(|slide| (SlideRef { slide, ..cursor }, None))
                .find(|(at, _)| self.enabled(*at))
                .or(stay),
        }
    }

    /// Whether nothing is on screen and the cursor is on the slide before one deleted
    /// ([`Show::replace_presentation_following`]), one that can be shown.
    fn after_a_deleted_slide(&self) -> bool {
        self.live.is_none()
            && self.before_deleted.is_some()
            && self.cursor.is_some_and(|at| self.slide_id(at) == self.before_deleted && self.enabled(at))
    }

    /// The slide before the cursor in the play order that is not disabled; at the start of the
    /// song it stays. The cursor's own slide when the one after it was deleted while it was on
    /// screen, or last on it.
    fn previous_target(&self) -> Option<(SlideRef, Option<usize>)> {
        let cursor = self.cursor?;
        if self.after_a_deleted_slide() {
            return Some((cursor, self.step));
        }
        let order = self.order(cursor.presentation);
        let stay = Some((cursor, self.step));
        match self.cursor_step(cursor, &order) {
            Some(here) => (0..here)
                .rev()
                .map(|step| (SlideRef { slide: order[step], ..cursor }, Some(step)))
                .find(|(at, _)| self.enabled(*at))
                .or(stay),
            None => (0..cursor.slide)
                .rev()
                .map(|slide| (SlideRef { slide, ..cursor }, None))
                .find(|(at, _)| self.enabled(*at))
                .or(stay),
        }
    }

    /// The selected song's first (or last) slide in its play order that is not disabled.
    fn edge_of_selected(&self, last: bool) -> Option<(SlideRef, Option<usize>)> {
        let order = self.order(self.selected);
        let at = |step: usize| (SlideRef { presentation: self.selected, slide: order[step] }, Some(step));
        let enabled = |(at, _): &(SlideRef, Option<usize>)| self.enabled(*at);
        if last { (0..order.len()).rev().map(at).find(enabled) } else { (0..order.len()).map(at).find(enabled) }
    }
}
