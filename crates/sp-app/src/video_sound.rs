//! Whether a video is heard, and how loud, is decided here, by where it plays. Whatever opens a
//! video (the first time, or again with FFmpeg once the system's player has given up on it) says
//! how loud as it opens it ([`open`]), so no player can start with its sound on by oversight.

use std::path::Path;

use sp_model::Uuid;

use crate::home::HomeState;

/// Where a video plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The media layer.
    Media,
    /// The Announcements layer, as this media bin item.
    Announcements(Uuid),
    /// A box of the slide on screen, or of its theme's layout.
    SlideBox,
    /// A box that only a stage screen's layout has: silent, as the room hears the slide's.
    StageBox,
}

/// How loud a video in `place` plays, from 0 (silent) to 1: the level for all video on the two
/// layers unless it is muted there, and nothing at all on a `quiet` run.
pub fn volume(state: Option<&HomeState>, quiet: bool, place: Place) -> f32 {
    let level = state.map_or(100, |state| state.video_level);
    let (level, muted) = match place {
        Place::Media => (level, state.and_then(|state| state.video_live.as_ref()).is_some_and(|live| live.muted)),
        Place::Announcements(item) => {
            let shown = state.and_then(|state| state.announcement_media.as_ref()).filter(|shown| shown.item == item);
            (level, shown.and_then(|shown| shown.video.as_ref()).is_some_and(|live| live.muted))
        }
        Place::SlideBox => (100, false),
        Place::StageBox => (100, true),
    };
    if quiet || muted { 0.0 } else { f32::from(level.min(100)) / 100.0 }
}

/// Opens a video, paused, as loud as `volume` says: the app opens one here, or
/// in [`open_beside`]. Its pictures are lent as `lend` says.
pub fn open(
    path: &Path,
    lend: sp_video::Lend,
    begin: sp_video::Begin,
    volume: f32,
) -> Result<sp_video::Player, String> {
    let mut player = sp_video::Player::open(path, lend, begin)?;
    player.set_volume(volume);
    Ok(player)
}

/// Opens the video `playing` plays a second time, to take over from it: silent, paused, and with
/// FFmpeg where that plays it.
pub fn open_beside(
    playing: &sp_video::Player,
    path: &Path,
    lend: sp_video::Lend,
    begin: sp_video::Begin,
) -> Result<sp_video::Player, String> {
    if !playing.uses_ffmpeg() {
        return open(path, lend, begin, 0.0);
    }
    let mut player = sp_video::Player::open_with_ffmpeg(path, lend, begin)?;
    player.set_volume(0.0);
    Ok(player)
}

/// A video that is to play in a box.
pub struct Wanted {
    /// The file, as the box names it.
    pub file: String,
    pub place: Place,
    /// Once, on the slide of this id, and it stays on its last picture; the others go round.
    pub once: Option<Uuid>,
}

/// A video playing in a box, on the slide on screen or on a stage screen's layout.
pub struct BoxVideo {
    /// The file, as the box names it.
    pub file: String,
    pub player: sp_video::Player,
    place: Place,
    /// As it was wanted: see [`Wanted::once`].
    once: Option<Uuid>,
}

impl BoxVideo {
    /// Opens it and plays it.
    pub fn play(wanted: Wanted, path: &Path, quiet: bool) -> Result<BoxVideo, String> {
        let Wanted { file, place, once } = wanted;
        let player = open_box(path, volume(None, quiet, place), once.is_some())?;
        Ok(BoxVideo { file, player, place, once })
    }

    /// Whether it is the one wanted, and only plays on. One that plays once begins anew on another
    /// slide, where it would else stand on its last picture.
    fn is(&self, wanted: &Wanted) -> bool {
        self.file == wanted.file && (wanted.once.is_none() || self.once == wanted.once)
    }

    /// It plays on, now in `place`: heard, or not, as that says.
    fn move_to(&mut self, place: Place, quiet: bool) {
        if self.place != place {
            self.place = place;
            self.player.set_volume(volume(None, quiet, place));
        }
    }
}

fn open_box(path: &Path, volume: f32, once: bool) -> Result<sp_video::Player, String> {
    let begin = sp_video::Begin { looping: !once, ..Default::default() };
    let mut player = open(path, crate::lend_over(), begin, volume)?;
    player.play();
    Ok(player)
}

/// Every video to play in a box, each one time: those of the slide on screen, then those only on a
/// stage screen's layout. Each comes with the slide it plays once on, if it does.
pub fn boxes(on_slide: Vec<(String, Option<Uuid>)>, on_stage: Vec<(String, Option<Uuid>)>) -> Vec<Wanted> {
    let mut wanted: Vec<Wanted> = Vec::new();
    let slide = on_slide.into_iter().map(|video| (video, Place::SlideBox));
    for ((file, once), place) in slide.chain(on_stage.into_iter().map(|video| (video, Place::StageBox))) {
        if !wanted.iter().any(|have| have.file == file) {
            wanted.push(Wanted { file, place, once });
        }
    }
    wanted
}

/// Brings the videos `playing` in boxes to those `wanted`, in that order: one still wanted plays
/// on from where it is, in its place now; `open` opens the others (`None`: it couldn't); the rest
/// stop. Returns whether any stopped.
pub fn bring_to(
    playing: &mut Vec<BoxVideo>,
    wanted: Vec<Wanted>,
    quiet: bool,
    mut open: impl FnMut(Wanted) -> Option<BoxVideo>,
) -> bool {
    let mut kept = std::mem::take(playing);
    // The rest stop before any other is opened.
    let before = kept.len();
    kept.retain(|video| wanted.iter().any(|wanted| video.is(wanted)));
    let stopped = kept.len() < before;
    for wanted in wanted {
        let video = match kept.iter().position(|video| video.is(&wanted)) {
            Some(at) => {
                let mut video = kept.remove(at);
                video.move_to(wanted.place, quiet);
                video.once = wanted.once;
                if video.player.looping() == wanted.once.is_some() {
                    video.player.set_looping(wanted.once.is_none());
                }
                Some(video)
            }
            None => open(wanted),
        };
        playing.extend(video);
    }
    stopped
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box video with a player of FFmpeg's (`None`, with a line said, on a computer without it).
    fn playing_in(place: Place) -> Option<BoxVideo> {
        let made = open_box(Path::new("/x/none.mkv"), volume(None, false, place), false);
        let Ok(player) = made else {
            crate::tests::skipped("how loud a box's video is: this computer has no FFmpeg");
            return None;
        };
        Some(BoxVideo { file: "none.mkv".to_owned(), player, place, once: None })
    }

    /// The room heard a video that only a stage screen's layout shows, once the system's player had
    /// failed on it and FFmpeg played it instead.
    #[test]
    fn a_stage_screens_video_stays_silent_when_ffmpeg_takes_over() {
        let Some(mut stage) = playing_in(Place::StageBox) else { return };
        assert_eq!(stage.player.volume(), 0.0);
        stage.player.go_on_with_ffmpeg().unwrap();
        assert!(stage.player.playing());
        assert_eq!(stage.player.volume(), 0.0, "FFmpeg's player is as silent as the one before it");

        let Some(mut slide) = playing_in(Place::SlideBox) else { return };
        slide.player.go_on_with_ffmpeg().unwrap();
        assert_eq!(slide.player.volume(), 1.0, "the slide's is heard");
    }

    /// A video that plays once stood on its last picture on the next slide that had it too. It begins
    /// anew there, and not when its own slide is only sent again; one that goes round plays on.
    #[test]
    fn a_video_that_plays_once_begins_anew_on_another_slide_only() {
        let Some(video) = playing_in(Place::SlideBox) else { return };
        let file = video.file.clone();
        let [first, second] = [1, 2].map(|id| Some(Uuid::from_u128(id)));
        let mut playing = vec![BoxVideo { once: first, ..video }];
        let mut bring = |once: Option<Uuid>| {
            let mut opened = false;
            let stopped = bring_to(&mut playing, boxes(vec![(file.clone(), once)], Vec::new()), false, |wanted| {
                opened = true;
                playing_in(wanted.place).map(|video| BoxVideo { once: wanted.once, ..video })
            });
            assert_eq!(playing.len(), 1);
            (stopped, opened)
        };
        assert_eq!(bring(first), (false, false), "the same slide, sent again");
        assert_eq!(bring(second), (true, true), "the next slide");
        assert_eq!(bring(second), (false, false));
        assert_eq!(bring(None), (false, false), "it goes round from here");
        assert_eq!(bring(None), (false, false), "and on, over the slides");
        assert_eq!(bring(first), (true, true), "once again, from its start");
    }

    /// The slide with the video goes, and a stage screen's layout has the same one: it plays on
    /// there, and the room no longer hears it. It is heard again once a slide shows it.
    #[test]
    fn a_video_playing_on_is_heard_only_while_the_slide_has_it() {
        let Some(slide) = playing_in(Place::SlideBox) else { return };
        let file = slide.file.clone();
        let mut playing = vec![slide];
        let mut bring = |on_slide: &[&String], on_stage: &[&String]| {
            let named = |files: &[&String]| files.iter().map(|file| ((*file).clone(), None)).collect();
            let wanted = boxes(named(on_slide), named(on_stage));
            let stopped = bring_to(&mut playing, wanted, false, |_| panic!("it is playing already"));
            (stopped, playing.first().map(|video| video.player.volume()))
        };
        assert_eq!(bring(&[&file], &[&file]), (false, Some(1.0)), "on both: the room hears the slide's");
        assert_eq!(bring(&[], &[&file]), (false, Some(0.0)), "only on the stage");
        assert_eq!(bring(&[&file], &[]), (false, Some(1.0)), "on a slide again");
        assert_eq!(bring(&[], &[]), (true, None));
    }

    #[test]
    fn a_muted_video_is_silent_on_the_layer_it_is_muted_on() {
        let live = |muted| crate::home::VideoLive {
            name: "Baptism".to_owned(),
            position: 0.0,
            duration: None,
            playing: true,
            looping: true,
            sound: true,
            muted,
            end_action: sp_model::VideoEnd::Loop,
            in_playlist: false,
            settings: sp_model::VideoSettings::default(),
            start_past: None,
        };
        let (item, other) = (Uuid::new_v4(), Uuid::new_v4());
        let mut state = HomeState { video_level: 80, video_live: Some(live(false)), ..HomeState::default() };
        let shown = crate::announcements::Shown { item, video: Some(live(true)), over_slides: true };
        state.announcement_media = Some(shown);
        let loud = |state: &HomeState, place| volume(Some(state), false, place);
        assert_eq!(loud(&state, Place::Media), 0.8);
        // Opened anew too (played again, or with FFmpeg): the window still says it is muted.
        assert_eq!(loud(&state, Place::Announcements(item)), 0.0);
        assert_eq!(loud(&state, Place::Announcements(other)), 0.8, "another video isn't muted by it");
        state.video_live = Some(live(true));
        assert_eq!(loud(&state, Place::Media), 0.0);
        state.video_live = None;
        assert_eq!(volume(Some(&state), true, Place::Media), 0.0, "a quiet run");
    }

    /// The box's player as the app opens it gives planes, and keeps a see-through video's alpha.
    #[test]
    fn slide_box_video_lends_planes_and_keeps_alpha_rows() {
        crate::tests::assert_box_video_formats("slide-box", |path| open_box(path, 0.0, false));
    }
}
