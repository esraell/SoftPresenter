//! The preview's readout while media is on screen by itself: no slide over it, and no
//! announcements playing. The figure, which is a slide's number while a slide is on, is then
//! the one number that matters for the media (a video's time left, a video input's time on
//! screen, a media playlist's place), and its line of words goes where a slide's "Next:" line
//! goes. `studio::preview_block` draws what [`of`] gives.

use std::time::{Duration, Instant};

use sp_engine::Show;
use sp_model::{ImageFit, MediaItem, Uuid, VideoEnd};

use crate::home::{HomeState, VideoLive};
use crate::i18n::{t, tf};

/// Where a media playlist playing item after item has got to, for the readout: the app works it
/// out as it draws (`App::media_turn`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaTurn {
    pub playlist: Uuid,
    /// The place of the item shown among the playlist's items that play, from 1.
    pub place: usize,
    pub of: usize,
    /// The item its timer brings, by its name in the media strip; none when it has no other.
    pub next: Option<String>,
}

/// The large figure at the readout's left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Figure {
    /// A time, counting: "1:32".
    Time(String),
    /// A place among several: "02" and "/05".
    Place(usize, usize),
    /// Nothing to count: "--" (a video input with no picture, a video whose length isn't known).
    Dashes,
    /// No place: "--" and "/--" (a picture).
    NoPlace,
}

impl Figure {
    /// The figure's large part and the small part after it.
    pub fn words(&self) -> (String, String) {
        match self {
            Figure::Time(time) => (time.clone(), String::new()),
            Figure::Place(at, of) => (format!("{at:02}"), format!("/{of:02}")),
            Figure::Dashes => ("--".to_owned(), String::new()),
            Figure::NoPlace => ("--".to_owned(), "/--".to_owned()),
        }
    }
}

/// What the readout says of the media on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaReadout {
    pub figure: Figure,
    /// The first line: what it is, bright ("Video", or its media playlist's name), and its name.
    pub what: String,
    pub name: String,
    /// The line where a slide's "Next:" line goes; nothing when there is nothing to say. It is a
    /// "Next:" line only for a media playlist with another item to bring, and for a video set
    /// to go on to the next item.
    pub second: Option<String>,
    /// How long until the figure changes by itself with nothing else redrawing the window (a
    /// video input's time on screen); none for a figure that stands, or one the app redraws.
    pub wake: Option<Duration>,
}

/// The readout for the media on screen by itself; none while a slide is on screen, while the
/// announcements play, or with no media on screen.
pub fn of(show: &Show, state: &HomeState, now: Instant) -> Option<MediaReadout> {
    if show.live().is_some() || state.announcement_live.is_some() {
        return None;
    }
    let item = show.live_media().and_then(|at| show.media().get(at))?;
    let name = crate::media::label(&item.name, show.media());
    let turn = state.media_turn.as_ref().filter(|turn| state.media_playing == Some(turn.playlist));
    let playlist = turn.and_then(|turn| state.media_playlists.iter().find(|playlist| playlist.id == turn.playlist));
    if let (Some(turn), Some(playlist)) = (turn, playlist) {
        let next = turn.next.as_ref().map(|next| tf("right.next.what", "Next: {what}", &[("what", next)]));
        return Some(MediaReadout {
            figure: Figure::Place(turn.place, turn.of),
            what: playlist.name.clone(),
            name,
            second: Some(next.unwrap_or_else(|| t("right.readout.media_playlist", "Media playlist").to_owned())),
            wake: None,
        });
    }
    if item.ndi.is_some() {
        return Some(input(item, name, state, now));
    }
    let what = if crate::media::is_video(&item.path) {
        t("right.readout.video", "Video")
    } else {
        t("right.readout.picture", "Picture")
    };
    let readout = match state.video_live.as_ref().filter(|_| crate::media::is_video(&item.path)) {
        Some(video) => {
            // A video set to go on names what it goes on to, when something is there; with its own
            // item open it goes on to nothing and is taken off.
            let goes_on = video.end_action == VideoEnd::Next && !video.in_playlist;
            let taken_off = goes_on && state.end_only_takes_off;
            let next = state.next_line.clone().filter(|_| goes_on && !taken_off);
            let end = if taken_off { VideoEnd::Clear } else { video.end_action };
            MediaReadout {
                figure: video_left(video).map_or(Figure::Dashes, Figure::Time),
                what: what.to_owned(),
                name,
                second: Some(next.unwrap_or_else(|| video_line(video, end))),
                wake: None,
            }
        }
        // A video not playing yet (its first picture is still to come) says only what it is.
        None if crate::media::is_video(&item.path) => {
            MediaReadout { figure: Figure::Dashes, what: what.to_owned(), name, second: None, wake: None }
        }
        None => MediaReadout {
            figure: Figure::NoPlace,
            what: what.to_owned(),
            name,
            second: Some(scaling(item.fit).to_owned()),
            wake: None,
        },
    };
    Some(readout)
}

/// A video input: its time on screen since its first picture came, counting while it has a
/// picture; dashes until that picture comes (its handle says NO SIGNAL meanwhile), and dashes
/// and why once it has none (`HomeState::input_live`, kept by `App::keep_input_live`).
fn input(item: &MediaItem, name: String, state: &HomeState, now: Instant) -> MediaReadout {
    let what = t("right.readout.input", "Video input").to_owned();
    if let Some(why) = no_picture(&state.ndi, item) {
        return MediaReadout { figure: Figure::Dashes, what, name, second: Some(why.into_owned()), wake: None };
    }
    let live = state.input_live.as_ref().filter(|live| live.item == item.id);
    let since = live.filter(|live| live.signal == crate::video_inputs::Signal::Live).and_then(|live| live.since);
    let Some(since) = since else {
        // No picture yet: nothing to count, and the app draws the window again when one comes.
        return MediaReadout { figure: Figure::Dashes, what, name, second: None, wake: None };
    };
    let on = now.saturating_duration_since(since);
    let to_next = Duration::from_secs(1).saturating_sub(Duration::from_nanos(u64::from(on.subsec_nanos())));
    MediaReadout {
        figure: Figure::Time(crate::audio::clock(on)),
        what,
        name,
        // Its format is not said here: the stream's size and rate are read only while the stats
        // box under the preview is open, which shows them (`video_inputs::stat_rows`).
        second: None,
        wake: Some(to_next.max(Duration::from_millis(20))),
    }
}

/// Why a video input has no picture: what NDI says of it, or that its source stopped sending or
/// is still being looked for (in its tile's badge's words).
fn no_picture(view: &crate::ndi_in::NdiView, item: &MediaItem) -> Option<std::borrow::Cow<'static, str>> {
    view.media_reason(item).or_else(|| {
        let source = item.ndi_source()?;
        if let Some(why) = view.why(source) {
            return Some(crate::video_inputs::why_words(why).into());
        }
        if view.is_stopped(source) {
            return Some(t("inputs.badge.not_sending", "Not sending").into());
        }
        (!view.looked_for(source) && !view.found(source)).then(|| t("inputs.badge.looking", "Looking\u{2026}").into())
    })
}

/// A playing video's time left to its end point ("1:32"); none while its length isn't known.
fn video_left(video: &VideoLive) -> Option<String> {
    let (_, end) = video.bounds();
    let left = (end? - video.clamp(video.position)).max(0.0);
    Some(clock(left.ceil()))
}

/// A video's second line: how long it is between its start and end points, and what it does
/// at the end ("1:34 long · loops").
fn video_line(video: &VideoLive, at_end: VideoEnd) -> String {
    let then = match at_end {
        VideoEnd::Loop => t("right.readout.then.loops", "loops"),
        VideoEnd::Stop => t("right.readout.then.stops", "then stops"),
        VideoEnd::Clear => t("right.readout.then.clears", "then clears"),
        VideoEnd::Next => t("right.readout.then.next", "then the next item"),
    };
    let (start, end) = video.bounds();
    match end {
        Some(end) => {
            let long = tf("right.readout.long", "{time} long", &[("time", &clock((end - start).max(0.0).round()))]);
            format!("{long} \u{b7} {then}")
        }
        None => then.to_owned(),
    }
}

fn clock(seconds: f64) -> String {
    crate::audio::clock(Duration::try_from_secs_f64(seconds.max(0.0)).unwrap_or_default())
}

/// A picture's scaling, as its menu names it.
fn scaling(fit: ImageFit) -> &'static str {
    match fit {
        ImageFit::Fill => t("media.scaling.fill", "Scale to Fill"),
        ImageFit::Fit => t("media.scaling.fit", "Scale to Fit"),
        ImageFit::Stretch => t("media.scaling.stretch", "Stretch to Fill"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sp_engine::Command;
    use sp_model::{NdiMedia, parse_song_text};

    use super::*;

    /// A show of one song with `item` on the media layer, and nothing else on screen.
    fn showing(item: MediaItem) -> Show {
        let mut show = Show::new(vec![Arc::new(parse_song_text("Song", "Words\n"))]);
        show.add_media(MediaItem::new("Olive.jpg".into(), "/media/Olive.jpg".into()));
        show.add_media(item);
        show.apply(Command::ShowMedia(1));
        assert_eq!(show.live_media(), Some(1));
        show
    }

    fn video(position: f64, end_action: VideoEnd) -> VideoLive {
        VideoLive {
            name: "Countdown.mp4".to_owned(),
            position,
            duration: Some(94.0),
            playing: true,
            looping: end_action == VideoEnd::Loop,
            sound: true,
            muted: false,
            end_action,
            in_playlist: false,
            settings: Default::default(),
            start_past: None,
        }
    }

    fn a_video() -> MediaItem {
        MediaItem::new("Countdown.mp4".into(), "/media/Countdown.mp4".into())
    }

    fn a_picture() -> MediaItem {
        MediaItem::new("Graphite.png".into(), "/media/Graphite.png".into())
    }

    fn an_input() -> MediaItem {
        let settings = NdiMedia { source: Some("STREAM-PC (Camera 1)".to_owned()), muted: false };
        MediaItem::ndi(Uuid::new_v4(), "Camera 1".to_owned(), settings)
    }

    /// What the app keeps of the input `item` on the screens (`App::keep_input_live`).
    fn live_input(
        item: Uuid,
        signal: crate::video_inputs::Signal,
        since: Option<Instant>,
    ) -> crate::video_inputs::Live {
        crate::video_inputs::Live {
            item,
            source: "STREAM-PC (Camera 1)".to_owned(),
            muted: false,
            signal,
            since,
            seconds: 0,
            stream: crate::ndi_in::Stream::default(),
            meter: crate::ndi_in::Meter::default(),
        }
    }

    #[test]
    fn a_video_has_its_time_left_its_name_and_how_long_it_is_and_what_it_does_at_the_end() {
        let show = showing(a_video());
        let now = Instant::now();
        let mut state = HomeState { video_live: Some(video(2.0, VideoEnd::Loop)), ..HomeState::default() };
        let readout = of(&show, &state, now).expect("media by itself");
        assert_eq!(readout.figure, Figure::Time("1:32".to_owned()));
        assert_eq!(readout.figure.words(), ("1:32".to_owned(), String::new()), "no word beside the figure");
        assert_eq!((readout.what.as_str(), readout.name.as_str()), ("Video", "Countdown"));
        assert_eq!(readout.second.as_deref(), Some("1:34 long \u{b7} loops"));
        assert_eq!(readout.wake, None, "the app redraws as the video plays");
        let ends = [
            (VideoEnd::Stop, "1:34 long \u{b7} then stops"),
            (VideoEnd::Clear, "1:34 long \u{b7} then clears"),
            (VideoEnd::Next, "1:34 long \u{b7} then the next item"),
        ];
        for (end, line) in ends {
            state.video_live = Some(video(2.0, end));
            assert_eq!(of(&show, &state, now).expect("media").second.as_deref(), Some(line));
        }
        // Its length is what lies between its start and end points, and the time left runs to
        // its end point.
        let mut trimmed = video(20.0, VideoEnd::Stop);
        trimmed.settings.starts_at = Some(10.0);
        trimmed.settings.ends_at = Some(70.0);
        state.video_live = Some(trimmed);
        let readout = of(&show, &state, now).expect("media");
        assert_eq!(readout.figure, Figure::Time("0:50".to_owned()));
        assert_eq!(readout.second.as_deref(), Some("1:00 long \u{b7} then stops"));
        // Before its length is known, and before its first picture: no number, never a slide's.
        state.video_live = Some(VideoLive { duration: None, ..video(0.0, VideoEnd::Loop) });
        let readout = of(&show, &state, now).expect("media");
        assert_eq!((readout.figure, readout.second.as_deref()), (Figure::Dashes, Some("loops")));
        state.video_live = None;
        let readout = of(&show, &state, now).expect("media");
        assert_eq!((readout.figure, readout.what.as_str(), readout.second), (Figure::Dashes, "Video", None));
    }

    #[test]
    fn there_is_no_next_line_for_media_by_itself_but_for_a_video_set_to_go_on_and_a_playlist() {
        let now = Instant::now();
        let next = Some("Next: Song, slide 1".to_owned());
        // A looping video, one that stops and one that clears: what Next would do is not said.
        let show = showing(a_video());
        for end in [VideoEnd::Loop, VideoEnd::Stop, VideoEnd::Clear] {
            let state =
                HomeState { video_live: Some(video(2.0, end)), next_line: next.clone(), ..HomeState::default() };
            let second = of(&show, &state, now).expect("media").second.expect("its length");
            assert!(!second.starts_with("Next"), "{second}");
        }
        // A video set to go on names what it goes on to.
        let mut state =
            HomeState { video_live: Some(video(2.0, VideoEnd::Next)), next_line: next.clone(), ..HomeState::default() };
        assert_eq!(of(&show, &state, now).expect("media").second, next);
        // With its own item open it is only taken off.
        state.end_only_takes_off = true;
        assert_eq!(of(&show, &state, now).expect("media").second.as_deref(), Some("1:34 long \u{b7} then clears"));
        // In a playing media playlist its own end action is not what happens: no such line.
        state.video_live = Some(VideoLive { in_playlist: true, ..video(2.0, VideoEnd::Next) });
        assert_eq!(
            of(&show, &state, now).expect("media").second.as_deref(),
            Some("1:34 long \u{b7} then the next item")
        );
        // A picture: its scaling, never Next.
        let show = showing(a_picture());
        let state = HomeState { next_line: next.clone(), ..HomeState::default() };
        assert_eq!(of(&show, &state, now).expect("media").second.as_deref(), Some("Scale to Fill"));
        // A video input: nothing, or why it has no picture.
        let show = showing(an_input());
        let mut state = HomeState { next_line: next, ..HomeState::default() };
        state.ndi.sources = vec!["STREAM-PC (Camera 1)".to_owned()];
        state.ndi.looked = true;
        let input = show.media()[0].id;
        state.input_live = Some(live_input(input, crate::video_inputs::Signal::Live, Some(now)));
        assert_eq!(of(&show, &state, now).expect("media").second, None);
    }

    #[test]
    fn a_picture_has_no_place_its_name_and_its_scaling() {
        let mut item = a_picture();
        item.fit = ImageFit::Fit;
        let show = showing(item);
        let readout = of(&show, &HomeState::default(), Instant::now()).expect("media by itself");
        assert_eq!(readout.figure.words(), ("--".to_owned(), "/--".to_owned()));
        assert_eq!((readout.what.as_str(), readout.name.as_str()), ("Picture", "Graphite"));
        assert_eq!(readout.second.as_deref(), Some("Scale to Fit"));
        assert_eq!(readout.wake, None, "a picture's readout is not drawn again by itself");
    }

    #[test]
    fn a_video_input_counts_its_time_on_screen_and_says_why_it_has_no_picture() {
        use crate::video_inputs::{Counting, Signal};
        let camera = "STREAM-PC (Camera 1)";
        let counting_since = |was: &Option<Counting>, item, signal, now| {
            crate::video_inputs::counting_since(was.clone(), item, camera, signal, now)
        };
        let item = an_input();
        let id = item.id;
        let show = showing(item);
        let mut state = HomeState::default();
        state.ndi.sources = vec!["STREAM-PC (Camera 1)".to_owned()];
        state.ndi.looked = true;
        // On the screens, found on the network, its first picture still to come: no time runs
        // (its handle says NO SIGNAL), and nothing wakes the window for it.
        let clicked = Instant::now();
        let waiting = counting_since(&None, id, Signal::None, clicked);
        assert_eq!(waiting, None, "nothing counts before the first picture");
        state.input_live = Some(live_input(id, Signal::None, None));
        let readout = of(&show, &state, clicked + Duration::from_secs(4)).expect("media by itself");
        assert_eq!(readout.figure.words(), ("--".to_owned(), String::new()), "no time before a picture");
        assert_eq!((readout.second.as_deref(), readout.wake), (None, None));
        assert_eq!((readout.what.as_str(), readout.name.as_str()), ("Video input", "Camera 1"));
        // The first picture comes four seconds after the click: the count starts there, at 0:00.
        let began = clicked + Duration::from_secs(4);
        let counting = counting_since(&waiting, id, Signal::Live, began);
        let started = Some(Counting { item: id, source: camera.to_owned(), since: began });
        assert_eq!(counting, started, "the count starts at the first picture");
        state.input_live = Some(live_input(id, Signal::Live, Some(began)));
        assert_eq!(of(&show, &state, began).expect("media").figure.words().0, "0:00");
        let now = began + Duration::from_millis(42_250);
        assert_eq!(counting_since(&counting, id, Signal::Live, now), counting, "the same item counts on");
        assert_eq!(counting_since(&counting, id, Signal::Gone, now), counting, "through a stop, too");
        let other = Uuid::new_v4();
        assert_eq!(counting_since(&counting, other, Signal::None, now), None, "another input starts again");
        assert_eq!(counting_since(&counting, other, Signal::Live, now).map(|counting| counting.since), Some(now));
        // Change Input… on the tile on screen: its new input starts again, at its own first picture.
        let changed =
            |signal| crate::video_inputs::counting_since(counting.clone(), id, "STREAM-PC (Pulpit)", signal, now);
        assert_eq!(changed(Signal::None), None, "the old input's count is let go");
        assert_eq!(changed(Signal::Live).map(|counting| counting.since), Some(now));
        // What is kept of another input says nothing of this one.
        state.input_live = Some(live_input(other, Signal::Live, Some(began)));
        assert_eq!(of(&show, &state, now).expect("media").figure, Figure::Dashes);
        state.input_live = Some(live_input(id, Signal::Live, Some(began)));
        let readout = of(&show, &state, now).expect("media by itself");
        assert_eq!(readout.figure.words(), ("0:42".to_owned(), String::new()));
        assert_eq!((readout.what.as_str(), readout.name.as_str()), ("Video input", "Camera 1"));
        assert_eq!(readout.wake, Some(Duration::from_millis(750)), "drawn again when the second turns");
        // It stops sending: no number, and why.
        state.ndi.stopped = vec!["STREAM-PC (Camera 1)".to_owned()];
        let readout = of(&show, &state, now).expect("media");
        assert_eq!(
            (readout.figure, readout.second.as_deref(), readout.wake),
            (Figure::Dashes, Some("Not sending"), None)
        );
        // Not found on the network: the same, in the tile's own words.
        state.ndi.stopped.clear();
        state.ndi.sources.clear();
        let readout = of(&show, &state, now).expect("media");
        assert_eq!((readout.figure, readout.second.as_deref()), (Figure::Dashes, Some("Not found on the network")));
    }

    #[test]
    fn a_media_playlist_has_its_place_its_name_and_the_item_its_timer_brings() {
        let show = showing(a_picture());
        let playlist = crate::media::Playlist {
            id: Uuid::new_v4(),
            name: "Announcements".to_owned(),
            files: vec!["/media/Olive.jpg".into(), "/media/Graphite.png".into()],
            folder: None,
            sample: false,
            seconds: None,
            own: Vec::new(),
            announce: false,
        };
        let turn = MediaTurn { playlist: playlist.id, place: 2, of: 5, next: Some("Olive".to_owned()) };
        let mut state = HomeState {
            media_playing: Some(playlist.id),
            media_turn: Some(turn.clone()),
            media_playlists: vec![playlist],
            ..HomeState::default()
        };
        let readout = of(&show, &state, Instant::now()).expect("media by itself");
        assert_eq!(readout.figure.words(), ("02".to_owned(), "/05".to_owned()));
        assert_eq!((readout.what.as_str(), readout.name.as_str()), ("Announcements", "Graphite"));
        assert_eq!(readout.second.as_deref(), Some("Next: Olive"));
        // With no other item to bring, it says what it is.
        state.media_turn = Some(MediaTurn { next: None, place: 1, of: 1, ..turn });
        let readout = of(&show, &state, Instant::now()).expect("media");
        assert_eq!(readout.second.as_deref(), Some("Media playlist"));
        // Stopped: the item is a picture by itself again.
        state.media_playing = None;
        let readout = of(&show, &state, Instant::now()).expect("media");
        assert_eq!((readout.figure, readout.what.as_str()), (Figure::NoPlace, "Picture"));
    }

    #[test]
    fn a_slide_or_the_announcements_on_screen_keep_the_readout_theirs() {
        let mut show = showing(a_picture());
        let mut state = HomeState::default();
        let now = Instant::now();
        assert!(of(&show, &state, now).is_some());
        // The announcements play: the readout is theirs.
        let item = show.media()[0].id;
        state.announcement_live = Some((crate::announcements::Announce::Media(item), "Olive.jpg".to_owned()));
        assert_eq!(of(&show, &state, now), None);
        state.announcement_live = None;
        // A slide goes on over the picture: the readout is the slide's.
        show.apply(Command::GoTo(sp_engine::SlideRef { presentation: 0, slide: 0 }));
        assert_eq!(of(&show, &state, now), None);
        // Nothing on the media layer: nothing to say.
        show.apply(Command::ClearAll);
        assert_eq!(of(&show, &state, now), None);
    }
}
