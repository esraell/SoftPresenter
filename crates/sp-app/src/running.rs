//! What Next, Previous and Enter do in a playlist: the rules for running a service by the keys.
//!
//! The keys act on the open item. While the open item is the one on screen, Next and Previous
//! step through it; once Up, Down or a click has opened another item, the next Next or Previous
//! starts that item at its first slide (a picture or video is shown, a media playlist plays).
//! A slide from outside the playlist (a reading from the Bible page, a song from a library) is
//! the exception while it is on screen: they go on with it, and the open item waits; at its last
//! slide Next starts the open item (Previous at its first stays), and once it has been cleared,
//! Next and Previous start the open item. Next always moves what the audience sees; opening an
//! item only lines it up (the owner, 2026-11-25). An open item that can't be shown now (a missing
//! picture) is gone past while words are on screen, and refused otherwise ([`step_past`]).
//! An open picture, video or media playlist that is on screen already isn't started again: with
//! words on, hidden or not, Next and Previous go on with them, as with words cleared over it, and with no words
//! on since, from the item to the song or passage after or before it ([`step_from_up`]).
//! At the end of a song Next goes on into the next song or Bible passage when Continuous is on,
//! passing over headers, placeholders, pictures and videos; Previous goes back the same way,
//! into the last slide of the item before. At either end of the playlist, or with Continuous
//! off, nothing changes and a refusal's cue says why.
//!
//! A slide can be picked to go on screen next: what the find box opens (a passage's first verse,
//! or a song's first slide or the slide found), the passage Scripture Lookup looks up (with
//! Return, or as the field is left with a reference typed), and in the Bible view the verse ↑ or ↓
//! moves to. Only Enter puts a picked slide on screen. While one
//! waits, Next and Previous go on with what is on screen (a song runs on to its end while the
//! reading waits), and with nothing on screen they say so and start nothing.
//!
//! Before Next is pressed, the line under the preview and `sp status` say what it would put on
//! screen ([`next_up`]), made from the same decision, so they never say other than the key does.
//!
//! Nothing here knows about the window: the app says what the playlist holds and where the
//! show is, and carries out what comes back.

use crate::i18n::{t, tf};
use sp_engine::{Command, Show, SlideRef};

/// One item of the playlist in front, as the keys see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// A song the show holds: its place among the show's presentations, and whether it has a
    /// slide that isn't switched off.
    Song { at: usize, slides: bool },
    /// A Bible passage the playlist keeps; its slides are made when it is gone into.
    Passage,
    /// A picture or video, by its place in the media bin while the bin has it.
    Media(Option<usize>),
    /// A media playlist, and whether it has anything to play.
    MediaPlaylist(bool),
    /// A header, a placeholder, a song the library doesn't have: nothing to show.
    Nothing,
}

impl Stop {
    /// Whether Next and Previous go on into it from the item before or after (a song or a
    /// passage with slides; never media, which would change what is behind the words).
    fn steps_into(self) -> bool {
        matches!(self, Stop::Song { slides: true, .. } | Stop::Passage)
    }

    /// Whether opening it and pressing a key has something to put on screen.
    pub(crate) fn startable(self) -> bool {
        self.steps_into() || matches!(self, Stop::Media(Some(_)) | Stop::MediaPlaylist(true))
    }

    /// Whether starting it put a slide of it on screen (`live` now, `before` until then). A picture
    /// or a media playlist leaves the slide there as it was, and so does an item that can't start.
    pub(crate) fn went_up(self, before: Option<SlideRef>, live: Option<SlideRef>) -> bool {
        let own = |at: SlideRef| matches!(self, Stop::Song { at: song, .. } if song == at.presentation);
        live.is_some_and(|at| before != live || own(at))
    }
}

/// Where the slide on screen (or the one last on screen, after a clear) comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Here {
    /// Nothing has been on screen yet.
    Nothing,
    /// A slide from outside the playlist in front: a song from a library, the Bible page.
    Elsewhere,
    /// A slide of this item of the playlist.
    Item(usize),
}

/// What the app knows when a key that runs the show is pressed.
pub struct Situation<'a> {
    /// The items of the playlist in front, in order, and what each is called.
    pub stops: &'a [Stop],
    pub titles: &'a [String],
    /// The open item, while the left column lists the playlist in front.
    pub open: Option<usize>,
    pub here: Here,
    /// The show has nothing further to step to in that direction within what is on screen
    /// (no slide and no click build left).
    pub at_end: bool,
    pub at_start: bool,
    pub continuous: bool,
    /// A slide picked and waiting for Enter, by what it is (`verse` or `slide`).
    pub picked: Option<&'static str>,
    /// A slide is on screen now (not cleared).
    pub showing: bool,
    /// The words were cleared over the picture, video or media playlist that is still on screen.
    pub words_cleared: bool,
}

/// What to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Do {
    /// Give the show this command (a step within what is on screen, or nothing to step to).
    Show(Command),
    /// Put this item on screen: a song or passage at its first slide, or at its last when
    /// `last` (Previous going back into it); a picture or video shown; a media playlist played.
    Start { item: usize, last: bool },
    /// Change nothing, and say this.
    Say(String),
    /// Change nothing: the show is at an end of what it steps through. Said only in a command's
    /// reply (to `sp` or a remote page), never in the window: reaching an end needs no notice
    /// (the owner, 2026-11-23).
    Stay(End),
}

/// Which end Next or Previous stayed at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// The last (or first) slide of a slide from outside the playlist.
    Slide { last: bool },
    /// The last or first slide of an item of the playlist (by its title), with Continuous off.
    ContinuousOff { title: String, last: bool },
    /// A picture, video or media playlist with no slide on, and Continuous off. The reply names it
    /// after this, as what is on screen.
    ContinuousOffMedia,
    /// The last or first slide of the playlist.
    Playlist { last: bool },
}

impl End {
    /// What a command's reply says.
    pub fn words(&self) -> String {
        let end = |last: bool| if last { "last" } else { "first" };
        match self {
            End::Slide { last } => format!("That is the {} slide.", end(*last)),
            End::ContinuousOff { title, last } => {
                format!("That is the {} slide of {title}, and Continuous is off.", end(*last))
            }
            End::ContinuousOffMedia => "Continuous is off.".to_owned(),
            End::Playlist { last } => format!("That is the {} slide of the playlist.", end(*last)),
        }
    }
}

/// What Next or Previous said instead of moving, for a command's reply: `at_end` when it stayed
/// at an end of what it steps through (said in the reply only).
pub struct Said {
    pub words: String,
    pub at_end: bool,
}

/// What Next or Previous does while a slide picked waits for Enter (`picked` says what it is):
/// with nothing on screen they put nothing on (not the picked slide, nor the song chosen) and
/// say how; with something on screen, `None`: they go on with it.
pub fn held_for_enter(picked: Option<&str>, showing: bool) -> Option<Do> {
    let what = picked.filter(|_| !showing)?;
    Some(Do::Say(match what {
        "verse" => t("notices.enter.verse", "Press Enter to put the picked verse on screen.").to_owned(),
        "slide" => t("notices.enter.slide", "Press Enter to put the picked slide on screen.").to_owned(),
        what => tf("notices.enter.other", "Press Enter to put the picked {what} on screen.", &[("what", what)]),
    }))
}

/// Said when Enter, or Next with nothing on screen, has no verse in sight to put on.
pub fn none_picked() -> &'static str {
    t("notices.enter.none_picked", "No verse is picked. Click a verse, or type one and press Return.")
}

/// What Next (`forward`) or Previous does.
pub fn step(situation: &Situation, forward: bool) -> Do {
    let command = if forward { Command::Next } else { Command::Previous };
    if let Some(said) = held_for_enter(situation.picked, situation.showing) {
        return said;
    }
    let stops = situation.stops;
    let startable = |item: Option<usize>| item.filter(|at| stops.get(*at).is_some_and(|stop| stop.startable()));
    // A slide picked waits for Enter: the open item is not started over it.
    let open = situation.open.filter(|_| situation.picked.is_none());
    // The open item is not where the show is: it is started instead. A slide from elsewhere still
    // on screen (a reading from the Bible page, a song from a library) goes on, so it can be
    // finished while the next item is opened, and at its last slide Next starts the item opened;
    // once it has been cleared, the item opened is what Next and Previous mean (the owner,
    // 2026-11-25).
    match (situation.here, startable(open)) {
        (Here::Item(here), Some(open)) if here != open => return Do::Start { item: open, last: false },
        (Here::Nothing, Some(open)) => return Do::Start { item: open, last: false },
        (Here::Elsewhere, Some(open)) if !situation.showing => return Do::Start { item: open, last: false },
        (Here::Elsewhere, Some(open)) if forward && situation.at_end => return Do::Start { item: open, last: false },
        _ => {}
    }
    let edge = if forward { situation.at_end } else { situation.at_start };
    let Here::Item(here) = situation.here else {
        // Not in the playlist: the show steps, or stays at the end of what it shows.
        return if edge && situation.here == Here::Elsewhere {
            Do::Stay(End::Slide { last: forward })
        } else {
            Do::Show(command)
        };
    };
    if !edge {
        return Do::Show(command);
    }
    if !situation.continuous {
        let title = situation.titles.get(here).cloned().unwrap_or_default();
        return Do::Stay(End::ContinuousOff { title, last: forward });
    }
    match next_stop(stops, here, forward) {
        Some(item) => Do::Start { item, last: !forward },
        None => Do::Stay(End::Playlist { last: forward }),
    }
}

/// Whether a slide is on screen with its words showing (not hidden by Hide the Words).
pub fn words_on(show: &Show) -> bool {
    show.live().is_some() && !show.words_hidden()
}

/// What Next (`forward`) or Previous does with an open item that can't be shown now (a picture
/// or video that is missing, a media playlist with nothing to play): while a slide is on screen
/// and its words aren't hidden (`words_on`) they go on with it, as if the item weren't open, so
/// the keys never stick on it. With no words on, or none to go on to, the item is started all the
/// same: that is refused, and says why, and nothing goes on screen that nobody asked for.
pub fn step_past(situation: &Situation, words_on: bool, forward: bool) -> Do {
    let decided = step(situation, forward);
    let starts_it = matches!(&decided, Do::Start { item, .. } if Some(*item) == situation.open);
    if !starts_it || !words_on {
        return decided;
    }
    match step(&Situation { open: None, ..*situation }, forward) {
        Do::Stay(_) => decided,
        on => on,
    }
}

/// What Next (`forward`) or Previous does with an open picture, video or media playlist that is on
/// screen already: Next moves what the audience sees, and starting it again would move nothing. With
/// a slide on, its words hidden or not, they go on with it, as if the item weren't open (and the step
/// brings hidden words back, as ever); at the last slide of a song or reading from outside the
/// playlist, where Next starts the open item, it is on from that item.
/// With no slide on, the item is where the show is: with Continuous on they go into the song or
/// passage after or before it. Words cleared over it (for an instrumental) are gone on with first,
/// as long as they have a slide in that direction. After those of a song or reading from outside
/// the playlist it is on from the item; after those of the playlist, Next goes on from whichever of
/// the two is later in it, and Previous from the earlier, so neither turns back.
pub fn step_from_up(situation: &Situation, forward: bool) -> Do {
    let decided = step(situation, forward);
    let Do::Start { item, .. } = decided else { return decided };
    if Some(item) != situation.open {
        return decided;
    }
    // On from an item with nothing left in it. The open one is up already, so it must not lead here
    // either, or it would be started again.
    let from_item = |at| Situation { open: None, here: Here::Item(at), at_end: true, at_start: true, ..*situation };
    if situation.showing {
        let on = step(&Situation { open: None, ..*situation }, forward);
        // At the end of a slide's song or reading from outside the playlist the open item comes, and
        // that is up: on from it, if there is anything to go on to.
        if on == Do::Stay(End::Slide { last: true })
            && let next @ Do::Start { .. } = step(&from_item(item), forward)
        {
            return next;
        }
        return on;
    }
    let edge = if forward { situation.at_end } else { situation.at_start };
    let from = match situation.here {
        Here::Item(_) | Here::Elsewhere if situation.words_cleared && !edge => {
            return step(&Situation { open: None, ..*situation }, forward);
        }
        Here::Item(song) if situation.words_cleared && forward => song.max(item),
        Here::Item(song) if situation.words_cleared => song.min(item),
        _ => item,
    };
    match step(&from_item(from), forward) {
        Do::Stay(End::ContinuousOff { .. }) => Do::Stay(End::ContinuousOffMedia),
        decided => decided,
    }
}

/// What Next would put on screen, said before it is pressed: the line under the preview and
/// `sp status`'s Next. Made from what Next decides ([`next_up`]), so it never says other than
/// the key does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NextUp {
    /// A slide of what is on screen (or was last): by its group's name, or by its number (from
    /// 1) when its group has none.
    Slide { name: Option<String>, number: usize },
    /// An item started, or a song with nothing shown yet: a song or passage at its first slide
    /// (`slides`), or a picture, a video or a media playlist shown; by its title.
    Item { title: String, slides: bool },
    /// The next step of the slide on screen, which stays: the `step`th of `of`.
    Step { step: usize, of: usize },
    /// Nothing: the playlist's last slide is on screen.
    PlaylistEnd,
    /// Nothing: an item's last slide is on screen, and Continuous is off.
    ContinuousOff,
    /// Nothing worth saying: Next would change nothing, or only say why it doesn't.
    Nothing,
}

impl NextUp {
    /// The line's words, in the window's language; `None` when it says nothing.
    pub fn words(&self) -> Option<String> {
        Some(match self {
            NextUp::Slide { name: Some(name), .. } => tf("right.next.what", "Next: {what}", &[("what", name)]),
            NextUp::Slide { name: None, number } => {
                tf("right.next.slide", "Next: slide {n}", &[("n", &number.to_string())])
            }
            NextUp::Item { title, slides: true } => tf("right.next.start", "Next: {item}, slide 1", &[("item", title)]),
            NextUp::Item { title, slides: false } => tf("right.next.what", "Next: {what}", &[("what", title)]),
            NextUp::Step { step, of } => {
                let numbers = [("step", &*step.to_string()), ("of", &*of.to_string())];
                tf("right.next.step", "Next: step {step} of {of}", &numbers)
            }
            NextUp::PlaylistEnd => {
                t("right.next.playlist_end", "Next: nothing \u{2014} end of the playlist").to_owned()
            }
            NextUp::ContinuousOff => {
                t("right.next.continuous_off", "Next: nothing \u{2014} Continuous is off").to_owned()
            }
            NextUp::Nothing => return None,
        })
    }
}

/// What Next would put on screen, from what it decides (`decided`: [`step`]'s answer, or the
/// app's on the Bible page and in the editors, with Continuous going on), the playlist's items
/// and their titles, and, when Next only steps the show or goes to one slide (a Bible passage's
/// verse looked up), that slide (`slide`, asked only then, with the slide gone to).
pub fn next_up(
    decided: &Do,
    stops: &[Stop],
    titles: &[String],
    slide: impl FnOnce(Option<SlideRef>) -> NextUp,
) -> NextUp {
    match decided {
        Do::Show(Command::Next) => slide(None),
        Do::Show(Command::GoTo(at)) => slide(Some(*at)),
        Do::Start { item, .. } => NextUp::Item {
            title: titles.get(*item).cloned().unwrap_or_default(),
            slides: stops.get(*item).is_some_and(|stop| stop.steps_into()),
        },
        Do::Stay(End::Playlist { .. }) => NextUp::PlaylistEnd,
        Do::Stay(End::ContinuousOff { .. } | End::ContinuousOffMedia) => NextUp::ContinuousOff,
        Do::Show(_) | Do::Say(_) | Do::Stay(End::Slide { .. }) => NextUp::Nothing,
    }
}

/// What Next will do, as a remote page is told it (the `live` part's `next`): for its Next key,
/// which never guesses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageNext {
    /// It puts this slide on: the title of its song or passage, its group's name if it has one,
    /// and the first line of the first words it gets.
    Slide { title: String, group: Option<String>, words: String },
    /// It sets the next click build of the slide on screen going.
    Build,
    /// Nothing: the last slide of the playlist (`service`), or of what is on screen.
    End { service: bool },
    /// The app doesn't know, or Next would only say why it does nothing.
    Unknown,
}

impl PageNext {
    /// The slide at `slide` of a song or passage; `Unknown` when it has none there.
    pub fn slide(song: &sp_model::Presentation, slide: usize) -> PageNext {
        let Some((group, slide)) = song.slide(slide) else { return PageNext::Unknown };
        let words = slide
            .first_words()
            .texts()
            .iter()
            .flat_map(|(_, text)| text.lines())
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or_default()
            .to_owned();
        let group = Some(group.name.trim()).filter(|name| !name.is_empty()).map(str::to_owned);
        PageNext::Slide { title: song.title.clone(), group, words }
    }

    /// As the page is sent it.
    pub fn json(&self) -> serde_json::Value {
        use serde_json::json;
        match self {
            PageNext::Slide { title, group, words } => {
                json!({"kind": "slide", "title": title, "group": group, "words": words})
            }
            PageNext::Build => json!({"kind": "build"}),
            PageNext::End { service } => json!({"kind": "end", "of": if *service { "service" } else { "item" }}),
            PageNext::Unknown => serde_json::Value::Null,
        }
    }
}

/// What Next does, as a remote page is told it, from what was decided (`App::next_decided`: with
/// the next item's start in place of the show's own Next where Continuous goes on into it).
/// `passage` gives the first slide of the passage at a place in the playlist.
pub fn page_next(show: &Show, decided: &Do, stops: &[Stop], passage: impl FnOnce(usize) -> PageNext) -> PageNext {
    let slide_at = |at: SlideRef| {
        show.presentations().get(at.presentation).map_or(PageNext::Unknown, |song| PageNext::slide(song, at.slide))
    };
    match decided {
        Do::Show(Command::Next) if show.builds_left() => PageNext::Build,
        // A slide sung twice running goes on to itself: nothing new for the screens
        // (`Show::next_on_screen`), but not the end.
        Do::Show(Command::Next) => match show.next_on_screen().or(show.live().and(show.upcoming())) {
            Some(at) => slide_at(at),
            // The Bible page and the editors step the show, which stays at the last slide.
            None if show.live().is_some() => PageNext::End { service: false },
            None => PageNext::Unknown,
        },
        Do::Show(Command::GoTo(at)) => slide_at(*at),
        Do::Start { item, .. } => match stops.get(*item) {
            Some(Stop::Song { at, .. }) => show
                .presentations()
                .get(*at)
                .and_then(|song| Some(PageNext::slide(song, *song.order().get(edge_step(song, false)?)?)))
                .unwrap_or(PageNext::Unknown),
            Some(Stop::Passage) => passage(*item),
            // A picture, a video or a media playlist is no slide.
            _ => PageNext::Unknown,
        },
        Do::Stay(End::Playlist { .. }) => PageNext::End { service: true },
        Do::Stay(End::ContinuousOff { .. } | End::ContinuousOffMedia | End::Slide { .. }) => {
            PageNext::End { service: false }
        }
        Do::Show(_) | Do::Say(_) => PageNext::Unknown,
    }
}

/// Where a song started from the playlist begins in the order it is sung: its first slide that
/// isn't switched off (its last with `last`). `None` when all are.
pub fn edge_step(song: &sp_model::Presentation, last: bool) -> Option<usize> {
    let order = song.order();
    let enabled = |step: &usize| song.slide(order[*step]).is_some_and(|(_, slide)| slide.enabled);
    if last { (0..order.len()).rev().find(enabled) } else { (0..order.len()).find(enabled) }
}

/// Where Next goes on from the end of an item without anyone pressing a key (a slide that
/// goes on by itself, the command line's `next`): into the next song or passage when
/// Continuous is on, and nowhere otherwise.
pub fn go_on(stops: &[Stop], here: Here, continuous: bool) -> Option<usize> {
    let Here::Item(here) = here else { return None };
    continuous.then(|| next_stop(stops, here, true)).flatten()
}

/// The first item after (or before) `here` that Next goes on into.
fn next_stop(stops: &[Stop], here: usize, forward: bool) -> Option<usize> {
    if forward {
        (here + 1..stops.len()).find(|at| stops[*at].steps_into())
    } else {
        (0..here.min(stops.len())).rev().find(|at| stops[*at].steps_into())
    }
}

/// Where Enter is pressed, as it matters to what it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listed {
    /// The Service view, with the playlist in front listed, and its open item.
    Playlist(Option<usize>),
    /// The Service view, with a library listed.
    Library,
    /// The Bible view.
    Bible,
}

/// What Enter does: a slide picked goes on screen. Otherwise, in the Service view, the open item
/// goes on screen from its first slide (with a library listed, the song chosen); in the Bible
/// view nothing does until a verse is picked.
pub fn enter(stops: &[Stop], listed: Listed, picked: Option<SlideRef>) -> Option<Do> {
    if let Some(slide) = picked {
        return Some(Do::Show(Command::GoTo(slide)));
    }
    match listed {
        Listed::Playlist(open) => {
            let open = open?;
            stops.get(open).filter(|stop| stop.startable()).map(|_| Do::Start { item: open, last: false })
        }
        Listed::Library => Some(Do::Show(Command::First)),
        Listed::Bible => None,
    }
}

/// Where ↑ (`down` false) or ↓ moves the pick in the Bible view's passage of `count` slides: to
/// the verse before or after the one picked, or with none picked the one on screen (`live`, by
/// its place in the passage), or with neither to the first (↓) or the last (↑). At either end
/// it stays (`None`), saying nothing.
pub fn move_pick(
    count: usize,
    picked: Option<usize>,
    live: Option<usize>,
    down: bool,
) -> Result<Option<usize>, &'static str> {
    if count == 0 {
        return Err(t("notices.bible.look_up_first", "Look a passage up first."));
    }
    Ok(match picked.or(live).filter(|at| *at < count) {
        Some(at) if down => (at + 1 < count).then_some(at + 1),
        Some(at) => at.checked_sub(1),
        None if down => Some(0),
        None => Some(count - 1),
    })
}

/// What Space or an arrow does while a slide is picked (the owner's rule, 2026-11-21).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickKey {
    /// Put the picked slide on screen, as Enter does.
    TakeIt,
    /// Move the pick to the next (true) or the previous slide, putting nothing on.
    Move(bool),
    /// Not the pick's: run what is on screen as ever.
    Pass,
}

/// Which: with nothing on screen, Space takes the pick and → / ← move it; with something on
/// screen (or no pick, or in an editor) they run the show as ever, so a song can be finished
/// with a reading picked and waiting for Enter.
pub fn pick_key(space: bool, right: bool, left: bool, picked: bool, showing: bool, editing: bool) -> PickKey {
    if !picked || showing || editing {
        return PickKey::Pass;
    }
    if space {
        PickKey::TakeIt
    } else if right || left {
        PickKey::Move(right)
    } else {
        PickKey::Pass
    }
}

/// The slide after (`forward`) or before `at` in a song's or passage's order (as sung), or its
/// first when `at` is not in it; `None` past either end.
pub fn pick_beside(order: &[usize], at: usize, forward: bool) -> Option<usize> {
    match order.iter().position(|slide| *slide == at) {
        Some(place) if forward => order.get(place + 1).copied(),
        Some(place) => place.checked_sub(1).and_then(|place| order.get(place).copied()),
        None => order.first().copied(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A command's song goes on leading Next while a picture is started over it.
    #[test]
    fn only_a_slide_going_up_takes_the_place_of_the_one_before() {
        let at = |presentation, slide| Some(SlideRef { presentation, slide });
        let (song, picture) = (Stop::Song { at: 1, slides: true }, Stop::Media(Some(0)));
        assert!(song.went_up(at(0, 1), at(1, 0)));
        assert!(song.went_up(at(1, 0), at(1, 0)), "its own slide, up already");
        assert!(Stop::Passage.went_up(None, at(4, 2)));
        for stop in [picture, Stop::MediaPlaylist(true)] {
            assert!(!stop.went_up(at(1, 0), at(1, 0)) && !stop.went_up(None, None), "{stop:?}");
        }
        assert!(!song.went_up(at(0, 1), at(0, 1)) && !Stop::Passage.went_up(None, None), "nothing went up");
    }

    /// The playlist the tests run: a video, a header, two songs, a header, a passage, a
    /// placeholder, a song and a media playlist, as a service might be.
    fn service() -> (Vec<Stop>, Vec<String>) {
        let stops = vec![
            Stop::Media(Some(0)),
            Stop::Nothing,
            Stop::Song { at: 0, slides: true },
            Stop::Song { at: 1, slides: true },
            Stop::Nothing,
            Stop::Passage,
            Stop::Nothing,
            Stop::Song { at: 2, slides: true },
            Stop::MediaPlaylist(true),
        ];
        let titles = ["Walk-in", "Worship", "Alpha", "Beta", "The Word", "John 3:16-18", "Sermon", "Gamma", "Loop"]
            .map(str::to_owned)
            .to_vec();
        (stops, titles)
    }

    fn situation<'a>(
        (stops, titles): &'a (Vec<Stop>, Vec<String>),
        here: Here,
        open: Option<usize>,
        at_end: bool,
        at_start: bool,
    ) -> Situation<'a> {
        Situation {
            stops,
            titles,
            open,
            here,
            at_end,
            at_start,
            continuous: true,
            picked: None,
            showing: true,
            words_cleared: false,
        }
    }

    /// With an open item that can't be shown now (the video at 0), the keys go on in the slide on
    /// screen; with none on, or at an end of it, they start the item all the same, to be refused.
    #[test]
    fn an_open_item_that_would_be_refused_is_gone_past_only_while_a_slide_is_on_and_can_go_on() {
        let playlist = service();
        let refused = Do::Start { item: 0, last: false };
        let step = |here, at_end, at_start, continuous, showing, forward| {
            let s = Situation { continuous, showing, ..situation(&playlist, here, Some(0), at_end, at_start) };
            step_past(&s, showing, forward)
        };
        let (next, previous) = (Do::Show(Command::Next), Do::Show(Command::Previous));
        // Alpha (2) then Beta (3), mid-song and at its ends.
        assert_eq!(step(Here::Item(2), false, false, true, true, true), next);
        assert_eq!(step(Here::Item(2), false, false, true, true, false), previous);
        assert_eq!(step(Here::Item(2), true, false, true, true, true), Do::Start { item: 3, last: false });
        assert_eq!(step(Here::Item(3), false, true, true, true, false), Do::Start { item: 2, last: true });
        assert_eq!(step(Here::Item(2), true, false, false, true, true), refused, "Continuous off");
        assert_eq!(step(Here::Item(7), true, false, true, true, true), refused, "the last song");
        assert_eq!(step(Here::Item(2), false, true, true, true, false), refused, "the first song");
        // A reading from outside the playlist.
        assert_eq!(step(Here::Elsewhere, false, false, true, true, true), next);
        assert_eq!(step(Here::Elsewhere, true, false, true, true, true), refused);
        // A slide on with its words hidden: they don't come back.
        let mut show = Show::new(vec![std::sync::Arc::new(sp_model::parse_song_text("Alpha", "One\n\nTwo\n"))]);
        let mid_song = situation(&playlist, Here::Item(2), Some(0), false, false);
        for (command, then) in [
            (Command::GoTo(SlideRef { presentation: 0, slide: 0 }), &next),
            (Command::HideWords, &refused),
            (Command::ShowAgain, &next),
            (Command::ClearAll, &refused),
        ] {
            show.apply(command);
            assert_eq!(&step_past(&mid_song, words_on(&show), true), then, "{command:?}");
        }
        // No slide on: nothing goes up that nobody asked for.
        for here in [Here::Nothing, Here::Elsewhere, Here::Item(2)] {
            for forward in [true, false] {
                assert_eq!(step(here, false, false, true, false, forward), refused, "{here:?}");
            }
        }
    }

    /// With the open item (the video at 0, the media playlist at 8, a picture between two songs) on
    /// screen already, the keys go on: with words on, in them, and with no slide on, from the item.
    #[test]
    fn an_open_picture_that_is_on_screen_is_gone_on_from_and_not_started_again() {
        let mut playlist = service();
        playlist.0[4] = Stop::Media(Some(1));
        playlist.1[4] = "Garden".to_owned();
        let step = |open, here, (at_end, at_start), continuous, showing, forward| {
            let s = Situation { continuous, showing, ..situation(&playlist, here, Some(open), at_end, at_start) };
            step_from_up(&s, forward)
        };
        let (next, previous) = (Do::Show(Command::Next), Do::Show(Command::Previous));
        let (first, last) = (|item| Do::Start { item, last: false }, |item| Do::Start { item, last: true });
        let (mid, end, start) = ((false, false), (true, false), (false, true));
        for open in [0, 4, 8] {
            // Words on: Alpha (2) then Beta (3), mid-song and at its ends.
            assert_eq!(step(open, Here::Item(2), mid, true, true, true), next);
            assert_eq!(step(open, Here::Item(2), mid, false, true, true), next, "Continuous off");
            assert_eq!(step(open, Here::Item(2), mid, true, true, false), previous);
            assert_eq!(step(open, Here::Item(2), end, true, true, true), first(3));
            assert_eq!(step(open, Here::Item(3), start, true, true, false), last(2));
            let off = |last| Do::Stay(End::ContinuousOff { title: "Alpha".to_owned(), last });
            assert_eq!(step(open, Here::Item(2), end, false, true, true), off(true));
            assert_eq!(step(open, Here::Item(2), start, false, true, false), off(false));
            assert_eq!(step(open, Here::Item(7), end, true, true, true), Do::Stay(End::Playlist { last: true }));
            assert_eq!(step(open, Here::Item(2), start, true, true, false), Do::Stay(End::Playlist { last: false }));
            // A reading from outside the playlist goes on. At its end the open item comes, which is up:
            // on from that, and with nothing to go on to (or Continuous off) the reading stays.
            assert_eq!(step(open, Here::Elsewhere, mid, true, true, true), next);
            let stays = |last| Do::Stay(End::Slide { last });
            let after = [(0, first(2)), (4, first(5)), (8, stays(true))].into_iter().find(|(item, _)| *item == open);
            assert_eq!(step(open, Here::Elsewhere, end, true, true, true), after.expect("one of the three").1);
            assert_eq!(step(open, Here::Elsewhere, end, false, true, true), stays(true), "Continuous off");
            assert_eq!(step(open, Here::Elsewhere, start, true, true, false), stays(false), "Previous stays");
        }
        // No slide on, whatever was on last: on from the item itself.
        for here in [Here::Nothing, Here::Elsewhere, Here::Item(2), Here::Item(7)] {
            assert_eq!(step(4, here, mid, true, false, true), first(5), "{here:?}");
            assert_eq!(step(4, here, mid, true, false, false), last(3), "{here:?}");
            assert_eq!(step(0, here, mid, true, false, true), first(2), "{here:?}");
            assert_eq!(step(0, here, mid, true, false, false), Do::Stay(End::Playlist { last: false }), "{here:?}");
            assert_eq!(step(8, here, mid, true, false, true), Do::Stay(End::Playlist { last: true }), "{here:?}");
            for forward in [true, false] {
                let stays = step(4, here, mid, false, false, forward);
                assert_eq!(stays, Do::Stay(End::ContinuousOffMedia), "{here:?}");
                let Do::Stay(end) = &stays else { unreachable!() };
                assert_eq!(end.words(), "Continuous is off.");
                assert_eq!(next_up(&stays, &[], &[], |_| NextUp::Nothing), NextUp::ContinuousOff);
            }
        }
        // A slide picked waits for Enter, as ever.
        let picked = Situation {
            picked: Some("verse"),
            showing: false,
            ..situation(&playlist, Here::Nothing, Some(4), false, false)
        };
        assert!(matches!(step_from_up(&picked, true), Do::Say(_)));
    }

    /// Words cleared over the open picture (at 4, between Beta at 3 and Delta at 5) are gone on with.
    /// From their last slide it is on from the later of the two, and back from their first, from
    /// the earlier.
    #[test]
    fn words_cleared_over_an_open_picture_are_gone_on_with() {
        let mut playlist = service();
        playlist.0[4] = Stop::Media(Some(1));
        let step = |here, (at_end, at_start), continuous, forward| {
            let s = situation(&playlist, here, Some(4), at_end, at_start);
            step_from_up(&Situation { continuous, showing: false, words_cleared: true, ..s }, forward)
        };
        let (mid, end, start) = ((false, false), (true, false), (false, true));
        for continuous in [true, false] {
            for (edge, forward, command) in [
                (mid, true, Command::Next),
                (start, true, Command::Next),
                (mid, false, Command::Previous),
                (end, false, Command::Previous),
            ] {
                assert_eq!(step(Here::Item(2), edge, continuous, forward), Do::Show(command), "{edge:?}");
            }
        }
        assert_eq!(step(Here::Item(2), end, true, true), Do::Start { item: 5, last: false });
        assert_eq!(step(Here::Item(3), start, true, false), Do::Start { item: 2, last: true }, "not Beta's own end");
        assert_eq!(step(Here::Item(2), start, true, false), Do::Stay(End::Playlist { last: false }));
        // The picture is above the passage at 5.
        assert_eq!(step(Here::Item(5), end, true, true), Do::Start { item: 7, last: false }, "never back to it");
        assert_eq!(step(Here::Item(5), start, true, false), Do::Start { item: 3, last: true });
        for here in [Here::Item(2), Here::Item(5)] {
            assert_eq!(step(here, end, false, true), Do::Stay(End::ContinuousOffMedia), "{here:?}");
            assert_eq!(step(here, start, false, false), Do::Stay(End::ContinuousOffMedia), "{here:?}");
        }
        // The song is gone: on from the picture. One from outside the playlist is gone on with, and
        // then it is on from the picture.
        assert_eq!(step(Here::Nothing, mid, true, true), Do::Start { item: 5, last: false });
        for continuous in [true, false] {
            assert_eq!(step(Here::Elsewhere, mid, continuous, true), Do::Show(Command::Next));
            assert_eq!(step(Here::Elsewhere, mid, continuous, false), Do::Show(Command::Previous));
        }
        assert_eq!(step(Here::Elsewhere, end, true, true), Do::Start { item: 5, last: false });
        assert_eq!(step(Here::Elsewhere, start, true, false), Do::Start { item: 3, last: true });
        assert_eq!(step(Here::Elsewhere, end, false, true), Do::Stay(End::ContinuousOffMedia));
    }

    /// The words hidden over an open item that is on screen: Next and Previous go on in their song, as
    /// with them showing, and bring words back. The item isn't started again; one that isn't on screen
    /// yet is.
    #[test]
    fn words_hidden_over_an_open_picture_are_gone_on_with() {
        let mut playlist = service();
        playlist.0[4] = Stop::Media(Some(1));
        let song = |title: &str| std::sync::Arc::new(sp_model::parse_song_text(title, "One\n\nTwo\n\nThree\n"));
        let mut show = Show::new(vec![song("Alpha"), song("Beta")]);
        let at = |presentation, slide| SlideRef { presentation, slide };
        for open in [0, 4, 8] {
            for (forward, then) in [(true, 2), (false, 0)] {
                show.apply(Command::GoTo(at(0, 1)));
                show.apply(Command::HideWords);
                let s = situation(&playlist, Here::Item(2), Some(open), false, false);
                assert_eq!(step(&s, forward), Do::Start { item: open, last: false }, "not on screen yet");
                let Do::Show(command) = step_from_up(&s, forward) else { panic!("the show's own step") };
                show.apply(command);
                assert_eq!((show.live(), show.words_hidden()), (Some(at(0, then)), false), "{open} open");
            }
            let s = situation(&playlist, Here::Item(2), Some(open), true, false);
            assert_eq!(step_from_up(&s, true), Do::Start { item: 3, last: false }, "from the song's end");
        }
    }

    #[test]
    fn a_page_is_told_what_next_will_do_in_the_names_agreed() {
        use serde_json::json;
        let mut song = sp_model::parse_song_text("Harbour Lights", "[Chorus]\nSteady ground beneath us\nAnd on\n");
        let told = |song: &sp_model::Presentation, slide| PageNext::slide(song, slide).json();
        assert_eq!(
            told(&song, 0),
            json!({"kind": "slide", "title": "Harbour Lights", "group": "Chorus", "words": "Steady ground beneath us"})
        );
        assert_eq!(told(&song, 1), json!(null), "no such slide");
        song.groups[0].name = " ".to_owned();
        song.groups[0].slides[0].objects.clear();
        assert_eq!(told(&song, 0), json!({"kind": "slide", "title": "Harbour Lights", "group": null, "words": ""}));
        assert_eq!(PageNext::Build.json(), json!({"kind": "build"}));
        assert_eq!(PageNext::End { service: false }.json(), json!({"kind": "end", "of": "item"}));
        assert_eq!(PageNext::End { service: true }.json(), json!({"kind": "end", "of": "service"}));
        assert_eq!(PageNext::Unknown.json(), json!(null));
    }

    /// Next pressed through a song that sings its chorus twice running and has a click build, and
    /// then what it says it will do is what the show then does, with the words hidden and at a
    /// loop's end too.
    #[test]
    fn a_page_is_told_the_slide_the_show_then_puts_on() {
        let at = |presentation, slide| Command::GoTo(SlideRef { presentation, slide });
        let mut song = sp_model::parse_song_text("Alpha", "[Verse 1]\nOne\n\n[Chorus]\nSing\n\n[Verse 2]\nTwo\n");
        let groups = [0, 1, 1, 2].map(|group: usize| song.groups[group].id).to_vec();
        let twice =
            sp_model::Arrangement { id: sp_model::Uuid::new_v4(), name: "Twice".to_owned(), groups, auto: false };
        song.arrangement = Some(twice.id);
        song.arrangements = vec![twice];
        let click = sp_model::Build { on_click: true, ..sp_model::Build::of(sp_model::BuildEffect::Dissolve) };
        song.groups[2].slides[0].objects[0].build_in = Some(click);
        let mut looped = sp_model::parse_song_text("Notices", "First\n\nLast\n");
        looped.loops = true;
        let mut show = Show::new([song, looped].map(std::sync::Arc::new).to_vec());
        let no_passage = |_: usize| -> PageNext { panic!("no passage is next") };
        let told = |show: &Show| page_next(show, &Do::Show(Command::Next), &[], no_passage);
        let slide = |title: &str, group: &str, words: &str| PageNext::Slide {
            title: title.to_owned(),
            group: Some(group.to_owned()).filter(|group| !group.is_empty()),
            words: words.to_owned(),
        };
        show.apply(at(0, 0));
        let to_come = [
            slide("Alpha", "Chorus", "Sing"),
            slide("Alpha", "Chorus", "Sing"),
            slide("Alpha", "Verse 2", "Two"),
            PageNext::Build,
            PageNext::End { service: false },
        ];
        for (press, next) in to_come.iter().enumerate() {
            assert_eq!(&told(&show), next, "after Next {press} times");
            let (before, build) = (show.live(), show.build_step());
            show.apply(Command::Next);
            let live = show.live().expect("a slide on screen");
            match next {
                PageNext::Slide { .. } => assert_eq!(&PageNext::slide(&show.presentations()[0], live.slide), next),
                PageNext::Build => assert_eq!((show.live(), show.build_step()), (before, build + 1)),
                _ => assert_eq!((show.live(), show.build_step()), (before, build)),
            }
        }

        // The words hidden: the slide after them, which brings words back.
        show.apply(at(0, 0));
        show.apply(Command::HideWords);
        assert_eq!(told(&show), slide("Alpha", "Chorus", "Sing"));
        show.apply(Command::Next);
        assert_eq!((show.live(), show.words_hidden()), (Some(SlideRef { presentation: 0, slide: 1 }), false));

        // The words hidden with a build left: the build, and the words with it.
        show.apply(at(0, 2));
        show.apply(Command::HideWords);
        assert_eq!(told(&show), PageNext::Build);
        show.apply(Command::Next);
        assert_eq!((show.build_step(), show.words_hidden()), (1, false));

        // A loop goes round.
        show.apply(at(1, 1));
        let Some((group, _)) = show.presentations()[1].slide(0) else { panic!("a slide") };
        let round = slide("Notices", group.name.trim(), "First");
        assert_eq!(told(&show), round);
        show.apply(Command::Next);
        assert_eq!(show.live(), Some(SlideRef { presentation: 1, slide: 0 }));
    }

    #[test]
    fn a_page_is_told_the_item_next_starts_and_both_ends() {
        let mut song = sp_model::parse_song_text("Beta", "Off\n\nOn\n");
        song.groups[0].slides[0].enabled = false;
        let show = Show::new(vec![std::sync::Arc::new(song)]);
        let stops =
            [Stop::Song { at: 0, slides: true }, Stop::Passage, Stop::Media(Some(0)), Stop::MediaPlaylist(true)];
        let verse =
            PageNext::Slide { title: "John 3:16".to_owned(), group: None, words: "For God so loved".to_owned() };
        let told = |decided: Do| {
            page_next(&show, &decided, &stops, |item| {
                assert_eq!(item, 1);
                verse.clone()
            })
        };
        let start = |item| Do::Start { item, last: false };
        let PageNext::Slide { title, words, .. } = told(start(0)) else { panic!("a slide") };
        assert_eq!((title.as_str(), words.as_str()), ("Beta", "On"), "its first slide that isn't switched off");
        assert_eq!(told(start(1)), verse);
        assert_eq!(told(start(2)), PageNext::Unknown, "a picture is no slide");
        assert_eq!(told(start(3)), PageNext::Unknown, "nor is a media playlist");
        assert_eq!(told(Do::Stay(End::Playlist { last: true })), PageNext::End { service: true });
        assert_eq!(told(Do::Stay(End::Slide { last: true })), PageNext::End { service: false });
        let off = End::ContinuousOff { title: "Beta".to_owned(), last: true };
        assert_eq!(told(Do::Stay(off)), PageNext::End { service: false });
        assert_eq!(told(Do::Say("Press Enter".to_owned())), PageNext::Unknown);
    }

    /// A song sung again at the end: Alpha at 0 and again at 2, Beta between. Each copy is an
    /// item of its own: Next at the end of the first goes on to Beta, not to the second Alpha;
    /// Previous from the second goes back to Beta; the second copy opened while the first is on
    /// screen is started, as any other item is.
    #[test]
    fn a_song_in_the_playlist_twice_is_gone_through_as_two_items() {
        let stops = vec![
            Stop::Song { at: 0, slides: true },
            Stop::Song { at: 1, slides: true },
            Stop::Song { at: 0, slides: true },
        ];
        let playlist = (stops, ["Alpha", "Beta", "Alpha"].map(str::to_owned).to_vec());
        let s = situation(&playlist, Here::Item(0), Some(0), true, false);
        assert_eq!(step(&s, true), Do::Start { item: 1, last: false });
        let s = situation(&playlist, Here::Item(2), Some(2), true, true);
        assert_eq!(step(&s, true), Do::Stay(End::Playlist { last: true }), "the second copy is the last item");
        assert_eq!(step(&s, false), Do::Start { item: 1, last: true });
        let s = situation(&playlist, Here::Item(0), Some(2), false, false);
        assert_eq!(step(&s, true), Do::Start { item: 2, last: false }, "the other copy is another item");
        assert_eq!(go_on(&playlist.0, Here::Item(0), true), Some(1));
        let up = next_up(
            &step(&situation(&playlist, Here::Item(1), Some(1), true, false), true),
            &playlist.0,
            &playlist.1,
            |_| NextUp::Nothing,
        );
        assert_eq!(up, NextUp::Item { title: "Alpha".to_owned(), slides: true });
    }

    #[test]
    fn with_the_item_on_screen_open_the_keys_step_through_it() {
        let playlist = service();
        let s = situation(&playlist, Here::Item(2), Some(2), false, false);
        assert_eq!(step(&s, true), Do::Show(Command::Next));
        assert_eq!(step(&s, false), Do::Show(Command::Previous));
    }

    #[test]
    fn another_item_opened_is_started_at_its_first_slide_by_next_or_previous() {
        // Down opened Beta while Alpha is on screen: Right, and Left too, start Beta.
        let playlist = service();
        let s = situation(&playlist, Here::Item(2), Some(3), false, false);
        assert_eq!(step(&s, true), Do::Start { item: 3, last: false });
        assert_eq!(step(&s, false), Do::Start { item: 3, last: false });
        // Up opened the passage: it is started, not passed over.
        let playlist = service();
        let s = situation(&playlist, Here::Item(7), Some(5), false, false);
        assert_eq!(step(&s, true), Do::Start { item: 5, last: false });
    }

    #[test]
    fn an_open_video_is_shown_and_a_media_playlist_played_by_next() {
        let playlist = service();
        let s = situation(&playlist, Here::Item(2), Some(0), false, false);
        assert_eq!(step(&s, true), Do::Start { item: 0, last: false });
        let playlist = service();
        let s = situation(&playlist, Here::Item(2), Some(8), false, false);
        assert_eq!(step(&s, true), Do::Start { item: 8, last: false });
    }

    #[test]
    fn an_open_item_with_nothing_to_show_leaves_the_keys_on_the_item_on_screen() {
        // A header or a placeholder opened: Next goes on in the song on screen.
        let playlist = service();
        let s = situation(&playlist, Here::Item(2), Some(6), false, false);
        assert_eq!(step(&s, true), Do::Show(Command::Next));
    }

    #[test]
    fn before_anything_is_on_screen_next_starts_the_open_item() {
        let playlist = service();
        let s = situation(&playlist, Here::Nothing, Some(3), false, false);
        assert_eq!(step(&s, true), Do::Start { item: 3, last: false });
        let playlist = service();
        let s = situation(&playlist, Here::Nothing, None, false, false);
        assert_eq!(step(&s, true), Do::Show(Command::Next), "no item open: the show starts the song chosen");
    }

    #[test]
    fn at_the_end_of_a_song_next_goes_on_into_the_next_song() {
        let playlist = service();
        let s = situation(&playlist, Here::Item(2), Some(2), true, false);
        assert_eq!(step(&s, true), Do::Start { item: 3, last: false });
    }

    #[test]
    fn next_steps_into_a_bible_passage_over_a_header() {
        let playlist = service();
        let s = situation(&playlist, Here::Item(3), Some(3), true, false);
        assert_eq!(step(&s, true), Do::Start { item: 5, last: false });
    }

    #[test]
    fn next_passes_over_a_placeholder_and_previous_goes_back_into_the_last_slide_before() {
        let playlist = service();
        let s = situation(&playlist, Here::Item(5), Some(5), true, false);
        assert_eq!(step(&s, true), Do::Start { item: 7, last: false }, "over the placeholder into Gamma");
        let playlist = service();
        let s = situation(&playlist, Here::Item(7), Some(7), false, true);
        assert_eq!(step(&s, false), Do::Start { item: 5, last: true }, "back into the passage, at its last slide");
        let playlist = service();
        let s = situation(&playlist, Here::Item(5), Some(5), false, true);
        assert_eq!(step(&s, false), Do::Start { item: 3, last: true }, "and on back to Beta");
    }

    #[test]
    fn at_either_end_of_the_playlist_it_stays_and_says_so() {
        let playlist = service();
        let s = situation(&playlist, Here::Item(7), Some(7), true, false);
        assert_eq!(step(&s, true), Do::Stay(End::Playlist { last: true }));
        let playlist = service();
        let s = situation(&playlist, Here::Item(2), Some(2), false, true);
        assert_eq!(step(&s, false), Do::Stay(End::Playlist { last: false }));
    }

    #[test]
    fn with_continuous_off_next_stays_in_the_song_and_says_so() {
        let playlist = service();
        let mut s = situation(&playlist, Here::Item(2), Some(2), true, false);
        s.continuous = false;
        let Do::Stay(end) = step(&s, true) else { panic!("it stays") };
        assert_eq!(end.words(), "That is the last slide of Alpha, and Continuous is off.");
    }

    #[test]
    fn a_song_from_a_library_stays_at_its_end_and_says_so() {
        // Nothing startable open (a placeholder, or a library listed): it stays.
        let playlist = service();
        let mut s = situation(&playlist, Here::Elsewhere, Some(6), true, false);
        assert!(s.showing, "still on screen");
        assert_eq!(step(&s, true), Do::Stay(End::Slide { last: true }));
        s.open = None;
        assert_eq!(step(&s, true), Do::Stay(End::Slide { last: true }));
        let playlist = service();
        let s = situation(&playlist, Here::Elsewhere, Some(3), false, false);
        assert!(s.showing, "still on screen");
        assert_eq!(step(&s, true), Do::Show(Command::Next), "the open item isn't started over a song from elsewhere");
        assert_eq!(step(&s, false), Do::Show(Command::Previous), "nor by Previous");
    }

    #[test]
    fn at_a_readings_last_slide_next_starts_the_song_lined_up() {
        // A verse from the Bible page on screen at its last slide, Beta opened in the playlist
        // (lined up): Next starts Beta at its first slide (the owner, 2026-11-25). Continuous
        // has nothing to do with it: the item was opened.
        let playlist = service();
        let mut s = situation(&playlist, Here::Elsewhere, Some(3), true, false);
        assert!(s.showing, "still on screen");
        assert_eq!(step(&s, true), Do::Start { item: 3, last: false });
        s.continuous = false;
        assert_eq!(step(&s, true), Do::Start { item: 3, last: false });
        // Previous at the reading's first slide stays, as before.
        (s.at_end, s.at_start) = (false, true);
        assert_eq!(step(&s, false), Do::Stay(End::Slide { last: false }));
        // At a slide that is both its first and its last, Next starts Beta and Previous stays.
        s.at_end = true;
        assert_eq!(step(&s, true), Do::Start { item: 3, last: false });
        assert_eq!(step(&s, false), Do::Stay(End::Slide { last: false }));
    }

    #[test]
    fn at_a_readings_last_slide_next_starts_a_passage_or_a_video_lined_up() {
        let playlist = service();
        let mut s = situation(&playlist, Here::Elsewhere, Some(5), true, false);
        assert_eq!(step(&s, true), Do::Start { item: 5, last: false }, "the passage");
        s.open = Some(0);
        assert_eq!(step(&s, true), Do::Start { item: 0, last: false }, "a video is shown");
        s.open = Some(8);
        assert_eq!(step(&s, true), Do::Start { item: 8, last: false }, "a media playlist plays");
    }

    #[test]
    fn at_a_readings_last_slide_a_slide_picked_still_holds_the_keys() {
        // Beta open with a verse of the reading picked and waiting for Enter: Next stays at the
        // reading's last slide, as before; the pick waits.
        let playlist = service();
        let mut s = situation(&playlist, Here::Elsewhere, Some(3), true, false);
        s.picked = Some("verse");
        assert_eq!(step(&s, true), Do::Stay(End::Slide { last: true }));
    }

    #[test]
    fn once_a_reading_from_elsewhere_is_cleared_next_starts_the_song_opened_in_the_playlist() {
        // A verse from the Bible page went on screen and was cleared; then Beta was opened in the
        // playlist (a click, `sp playlist go`): Next starts Beta at its first slide, not the
        // reading's next verse (the owner, 2026-11-25). Previous too, as with nothing shown yet.
        let playlist = service();
        let mut s = situation(&playlist, Here::Elsewhere, Some(3), false, false);
        s.showing = false;
        assert_eq!(step(&s, true), Do::Start { item: 3, last: false });
        assert_eq!(step(&s, false), Do::Start { item: 3, last: false });
        // Cleared at the reading's last verse, or its first: the same.
        (s.at_end, s.at_start) = (true, true);
        assert_eq!(step(&s, true), Do::Start { item: 3, last: false });
        assert_eq!(step(&s, false), Do::Start { item: 3, last: false });
    }

    #[test]
    fn once_a_reading_from_elsewhere_is_cleared_next_starts_a_passage_opened_in_the_playlist() {
        let playlist = service();
        let mut s = situation(&playlist, Here::Elsewhere, Some(5), false, false);
        s.showing = false;
        assert_eq!(step(&s, true), Do::Start { item: 5, last: false });
        // A video opened is shown, as with nothing on screen yet.
        s.open = Some(0);
        assert_eq!(step(&s, true), Do::Start { item: 0, last: false });
    }

    #[test]
    fn once_a_reading_from_elsewhere_is_cleared_with_nothing_startable_open_it_goes_on_as_before() {
        let playlist = service();
        let mut s = situation(&playlist, Here::Elsewhere, Some(6), false, false);
        s.showing = false;
        assert_eq!(step(&s, true), Do::Show(Command::Next), "a placeholder open: the reading goes on");
        s.open = None;
        assert_eq!(step(&s, true), Do::Show(Command::Next), "no item open (a library listed): the same");
        s.at_end = true;
        assert_eq!(step(&s, true), Do::Stay(End::Slide { last: true }));
        // A verse picked and waiting for Enter still holds the keys.
        let mut s = situation(&playlist, Here::Elsewhere, Some(3), false, false);
        (s.showing, s.picked) = (false, Some("verse"));
        assert_eq!(step(&s, true), Do::Say("Press Enter to put the picked verse on screen.".to_owned()));
    }

    #[test]
    fn after_a_clear_the_item_on_screen_last_goes_on_where_it_was() {
        // Alpha cleared part way and still the open item: Next goes on in Alpha, as ever.
        let playlist = service();
        let mut s = situation(&playlist, Here::Item(2), Some(2), false, false);
        s.showing = false;
        assert_eq!(step(&s, true), Do::Show(Command::Next));
        assert_eq!(step(&s, false), Do::Show(Command::Previous));
    }

    /// What the line under the preview says, as `App::next_up` makes it: from what `step`
    /// decides, with `slide` standing in for the show's own next slide.
    fn line(s: &Situation) -> NextUp {
        let slide = |_| NextUp::Slide { name: Some("Verse 2".to_owned()), number: 2 };
        next_up(&step(s, true), s.stops, s.titles, slide)
    }

    #[test]
    fn the_next_line_says_what_next_would_put_on_screen() {
        let playlist = service();
        let item = |title: &str, slides: bool| NextUp::Item { title: title.to_owned(), slides };
        // The item on screen open: its next slide, as the show has it.
        let mut s = situation(&playlist, Here::Item(2), Some(2), false, false);
        assert_eq!(line(&s), NextUp::Slide { name: Some("Verse 2".to_owned()), number: 2 });
        // Another item opened: it starts; a video is shown, a media playlist plays.
        s.open = Some(3);
        assert_eq!(line(&s), item("Beta", true));
        s.open = Some(0);
        assert_eq!(line(&s), item("Walk-in", false));
        s.open = Some(8);
        assert_eq!(line(&s), item("Loop", false));
        // A placeholder opened: the song on screen goes on.
        s.open = Some(6);
        assert_eq!(line(&s), NextUp::Slide { name: Some("Verse 2".to_owned()), number: 2 });
        // At the end of a song, with Continuous on: the next song or passage, over a header.
        let s = situation(&playlist, Here::Item(3), Some(3), true, false);
        assert_eq!(line(&s), item("John 3:16-18", true));
        // At the end of the playlist, and with Continuous off: nothing, and why.
        let mut s = situation(&playlist, Here::Item(7), Some(7), true, false);
        assert_eq!(line(&s), NextUp::PlaylistEnd);
        s.here = Here::Item(2);
        s.open = Some(2);
        s.continuous = false;
        assert_eq!(line(&s), NextUp::ContinuousOff);
        // Nothing on screen yet, Beta open: Beta.
        let s = situation(&playlist, Here::Nothing, Some(3), false, false);
        assert_eq!(line(&s), item("Beta", true));
    }

    #[test]
    fn the_next_line_follows_a_reading_from_elsewhere() {
        let playlist = service();
        // On screen, part way: its next verse, even with Beta opened.
        let mut s = situation(&playlist, Here::Elsewhere, Some(3), false, false);
        assert_eq!(line(&s), NextUp::Slide { name: Some("Verse 2".to_owned()), number: 2 });
        // At its last slide with Beta lined up: Beta (the owner's rule, 2026-11-25).
        s.at_end = true;
        assert_eq!(line(&s), NextUp::Item { title: "Beta".to_owned(), slides: true });
        // With nothing lined up: nothing to say.
        s.open = Some(6);
        assert_eq!(line(&s), NextUp::Nothing);
        // Cleared, with Beta opened: Beta.
        let mut s = situation(&playlist, Here::Elsewhere, Some(3), false, false);
        s.showing = false;
        assert_eq!(line(&s), NextUp::Item { title: "Beta".to_owned(), slides: true });
        // A verse picked and waiting for Enter, with nothing on screen: Next only says so.
        s.picked = Some("verse");
        assert_eq!(line(&s), NextUp::Nothing);
        // With the reading on screen at its last slide, a pick waiting holds the keys: nothing.
        let mut s = situation(&playlist, Here::Elsewhere, Some(3), true, false);
        s.picked = Some("verse");
        assert_eq!(line(&s), NextUp::Nothing);
    }

    #[test]
    fn the_next_line_takes_the_show_s_slide_only_when_next_only_steps_it() {
        // The end of what is on screen with the slide still there: the show
        // has no slide to put on, and the line says nothing.
        let playlist = service();
        let s = situation(&playlist, Here::Item(2), Some(2), false, false);
        assert_eq!(next_up(&step(&s, true), s.stops, s.titles, |_| NextUp::Nothing), NextUp::Nothing);
        // On the Bible page and in the editors the app decides a plain step: the show's slide.
        let slide = NextUp::Slide { name: None, number: 4 };
        assert_eq!(
            next_up(&Do::Show(Command::Next), &[], &[], |aimed| {
                assert_eq!(aimed, None);
                slide.clone()
            }),
            slide
        );
        // On the Bible page with a passage just looked up and nothing on screen, Next goes to its
        // verse: the line is asked for that slide.
        let verse = SlideRef { presentation: 2, slide: 27 };
        let named = NextUp::Slide { name: Some("Romans 8:28".to_owned()), number: 28 };
        assert_eq!(
            next_up(&Do::Show(Command::GoTo(verse)), &[], &[], |aimed| {
                assert_eq!(aimed, Some(verse));
                named.clone()
            }),
            named
        );
    }

    #[test]
    fn the_next_lines_words_in_english_and_back_in_english_for_sp() {
        use crate::i18n::{Language, english_of, with_language};
        let item = |title: &str, slides: bool| NextUp::Item { title: title.to_owned(), slides };
        let said = |up: NextUp| with_language(Language::English, || up.words());
        assert_eq!(
            said(NextUp::Slide { name: Some("Verse 2".to_owned()), number: 4 }).as_deref(),
            Some("Next: Verse 2")
        );
        assert_eq!(said(NextUp::Slide { name: None, number: 4 }).as_deref(), Some("Next: slide 4"));
        assert_eq!(said(NextUp::Step { step: 3, of: 7 }).as_deref(), Some("Next: step 3 of 7"));
        assert_eq!(said(item("Amazing Grace", true)).as_deref(), Some("Next: Amazing Grace, slide 1"));
        assert_eq!(said(item("Walk-in.mp4", false)).as_deref(), Some("Next: Walk-in.mp4"));
        assert_eq!(said(NextUp::PlaylistEnd).as_deref(), Some("Next: nothing \u{2014} end of the playlist"));
        assert_eq!(said(NextUp::ContinuousOff).as_deref(), Some("Next: nothing \u{2014} Continuous is off"));
        assert_eq!(said(NextUp::Nothing), None);
        // The window in Russian: its words; `sp status` gives them back in English (the song's
        // own names stay as they are).
        let russian = with_language(Language::Russian, || item("Благодать", true).words()).unwrap_or_default();
        assert_eq!(russian, "Далее: Благодать, слайд 1");
        assert_eq!(english_of(&russian), "Next: Благодать, slide 1");
        let russian = with_language(Language::Russian, || NextUp::PlaylistEnd.words()).unwrap_or_default();
        assert_eq!(english_of(&russian), "Next: nothing \u{2014} end of the playlist");
    }

    #[test]
    fn an_end_stayed_at_is_said_as_before() {
        assert_eq!(End::Slide { last: true }.words(), "That is the last slide.");
        assert_eq!(End::Slide { last: false }.words(), "That is the first slide.");
        assert_eq!(End::Playlist { last: true }.words(), "That is the last slide of the playlist.");
        let off = End::ContinuousOff { title: "Alpha".to_owned(), last: false };
        assert_eq!(off.words(), "That is the first slide of Alpha, and Continuous is off.");
    }

    #[test]
    fn going_on_by_itself_follows_continuous_and_never_says_anything() {
        let (stops, _) = service();
        assert_eq!(go_on(&stops, Here::Item(3), true), Some(5));
        assert_eq!(go_on(&stops, Here::Item(3), false), None);
        assert_eq!(go_on(&stops, Here::Item(7), true), None);
        assert_eq!(go_on(&stops, Here::Elsewhere, true), None);
    }

    #[test]
    fn enter_puts_the_open_item_on_screen() {
        let (stops, _) = service();
        let playlist = |open| enter(&stops, Listed::Playlist(open), None);
        assert_eq!(playlist(Some(3)), Some(Do::Start { item: 3, last: false }));
        assert_eq!(playlist(Some(0)), Some(Do::Start { item: 0, last: false }), "a video is shown");
        assert_eq!(playlist(Some(6)), None, "a placeholder has nothing");
        assert_eq!(playlist(None), None);
        assert_eq!(enter(&stops, Listed::Library, None), Some(Do::Show(Command::First)), "the song chosen");
        assert_eq!(enter(&stops, Listed::Bible, None), None, "in the Bible view, nothing until a verse is picked");
    }

    #[test]
    fn enter_puts_a_picked_slide_on_screen_wherever_it_is_pressed() {
        let (stops, _) = service();
        let picked = SlideRef { presentation: 9, slide: 3 };
        for listed in [Listed::Playlist(Some(3)), Listed::Playlist(None), Listed::Library, Listed::Bible] {
            assert_eq!(enter(&stops, listed, Some(picked)), Some(Do::Show(Command::GoTo(picked))), "{listed:?}");
        }
    }

    #[test]
    fn while_a_slide_is_picked_next_and_previous_go_on_with_what_is_on_screen() {
        // Alpha on screen, Beta opened from the find box with a slide of it picked: the keys
        // run Alpha on, and leave Beta for Enter.
        let playlist = service();
        let mut s = situation(&playlist, Here::Item(2), Some(3), false, false);
        s.picked = Some("slide");
        assert_eq!(step(&s, true), Do::Show(Command::Next));
        assert_eq!(step(&s, false), Do::Show(Command::Previous));
        s.at_end = true;
        assert_eq!(step(&s, true), Do::Start { item: 3, last: false }, "Continuous goes on into the next song");
        // A song from a library on screen: it goes on as ever.
        let mut s = situation(&playlist, Here::Elsewhere, None, false, false);
        s.picked = Some("verse");
        assert_eq!(step(&s, true), Do::Show(Command::Next));
    }

    #[test]
    fn while_a_slide_is_picked_with_nothing_on_screen_next_puts_nothing_on() {
        let said = Do::Say("Press Enter to put the picked verse on screen.".to_owned());
        let playlist = service();
        for (here, open) in [(Here::Nothing, Some(3)), (Here::Nothing, None), (Here::Item(2), Some(3))] {
            let mut s = situation(&playlist, here, open, false, false);
            (s.picked, s.showing) = (Some("verse"), false);
            assert_eq!(step(&s, true), said, "{here:?}");
            assert_eq!(step(&s, false), said, "{here:?}");
        }
        assert_eq!(held_for_enter(Some("verse"), false), Some(said));
        assert_eq!(held_for_enter(Some("verse"), true), None, "something on screen goes on");
        assert_eq!(held_for_enter(None, false), None, "nothing picked: as ever");
    }

    #[test]
    fn up_and_down_move_the_pick_through_the_passage_and_stay_at_its_ends() {
        // Five verses. From the one picked.
        assert_eq!(move_pick(5, Some(1), None, true), Ok(Some(2)));
        assert_eq!(move_pick(5, Some(1), None, false), Ok(Some(0)));
        assert_eq!(move_pick(5, Some(4), Some(0), true), Ok(None), "it stays at the last verse");
        assert_eq!(move_pick(5, Some(0), None, false), Ok(None), "and at the first");
        // None picked: from the verse on screen.
        assert_eq!(move_pick(5, None, Some(2), true), Ok(Some(3)));
        assert_eq!(move_pick(5, None, Some(2), false), Ok(Some(1)));
        // Neither: the first, or the last.
        assert_eq!(move_pick(5, None, None, true), Ok(Some(0)));
        assert_eq!(move_pick(5, None, None, false), Ok(Some(4)));
        assert!(move_pick(0, None, None, true).is_err(), "no passage");
    }

    #[test]
    fn with_nothing_on_screen_space_takes_the_pick_and_the_arrows_move_it() {
        // Nothing on screen, a verse picked: Space puts it on, → and ← move the pick.
        assert_eq!(pick_key(true, false, false, true, false, false), PickKey::TakeIt);
        assert_eq!(pick_key(false, true, false, true, false, false), PickKey::Move(true));
        assert_eq!(pick_key(false, false, true, true, false, false), PickKey::Move(false));
        // A song on screen: Space and the arrows go on running it; Enter takes the pick.
        assert_eq!(pick_key(true, false, false, true, true, false), PickKey::Pass);
        assert_eq!(pick_key(false, true, false, true, true, false), PickKey::Pass);
        // No pick, or in an editor: as ever.
        assert_eq!(pick_key(true, false, false, false, false, false), PickKey::Pass);
        assert_eq!(pick_key(true, false, false, true, false, true), PickKey::Pass);
    }

    #[test]
    fn the_pick_moves_in_the_order_sung_and_stops_at_the_ends() {
        // An arrangement that sings slide 2 (the chorus) twice.
        let order = [0, 2, 1, 2, 3];
        assert_eq!(pick_beside(&order, 0, true), Some(2));
        assert_eq!(pick_beside(&order, 1, true), Some(2));
        assert_eq!(pick_beside(&order, 1, false), Some(2));
        assert_eq!(pick_beside(&order, 3, true), None, "the last");
        assert_eq!(pick_beside(&order, 0, false), None, "the first");
        assert_eq!(pick_beside(&order, 9, true), Some(0), "not in it: the first");
    }
}
