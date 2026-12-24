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

/// Opens a video, paused, as loud as `volume` says: the only place the app opens one.
/// Its pictures are lent as `lend` says.
pub fn open(
    path: &Path,
    with_ffmpeg: bool,
    lend: sp_video::Lend,
    begin: sp_video::Begin,
    volume: f32,
) -> Result<sp_video::Player, String> {
    let mut player = if with_ffmpeg {
        sp_video::Player::open_with_ffmpeg(path, lend, begin)
    } else {
        sp_video::Player::open(path, lend, begin)
    }?;
    player.set_volume(volume);
    Ok(player)
}

/// A video playing in a box, on the slide on screen or on a stage screen's layout.
pub struct BoxVideo {
    /// The file, as the box names it.
    pub file: String,
    pub player: sp_video::Player,
    place: Place,
}

impl BoxVideo {
    /// Opens it, looping, and plays it.
    pub fn play(file: String, path: &Path, place: Place, quiet: bool) -> Result<BoxVideo, String> {
        let player = open_box(path, false, volume(None, quiet, place))?;
        Ok(BoxVideo { file, player, place })
    }

    /// FFmpeg plays it from now on, in place of the system's player.
    pub fn go_to_ffmpeg(&mut self, path: &Path, quiet: bool) -> Result<(), String> {
        self.player = open_box(path, true, volume(None, quiet, self.place))?;
        Ok(())
    }

    /// It plays on, now in `place`: heard, or not, as that says.
    fn move_to(&mut self, place: Place, quiet: bool) {
        if self.place != place {
            self.place = place;
            self.player.set_volume(volume(None, quiet, place));
        }
    }
}

fn open_box(path: &Path, with_ffmpeg: bool, volume: f32) -> Result<sp_video::Player, String> {
    let begin = sp_video::Begin { looping: true, ..Default::default() };
    let mut player = open(path, with_ffmpeg, crate::lend_over(), begin, volume)?;
    player.play();
    Ok(player)
}

/// Every video to play in a box, each once: those of the slide on screen, then those only on a
/// stage screen's layout.
pub fn boxes(on_slide: Vec<String>, on_stage: Vec<String>) -> Vec<(String, Place)> {
    let mut wanted: Vec<(String, Place)> = Vec::new();
    let slide = on_slide.into_iter().map(|file| (file, Place::SlideBox));
    for (file, place) in slide.chain(on_stage.into_iter().map(|file| (file, Place::StageBox))) {
        if !wanted.iter().any(|(have, _)| *have == file) {
            wanted.push((file, place));
        }
    }
    wanted
}

/// Brings the videos `playing` in boxes to those `wanted`, in that order: one still wanted plays
/// on from where it is, in its place now; `open` opens the others (`None`: it couldn't); the rest
/// stop. Returns whether any stopped.
pub fn bring_to(
    playing: &mut Vec<BoxVideo>,
    wanted: Vec<(String, Place)>,
    quiet: bool,
    mut open: impl FnMut(String, Place) -> Option<BoxVideo>,
) -> bool {
    let mut kept = std::mem::take(playing);
    // The rest stop before any other is opened.
    let before = kept.len();
    kept.retain(|video| wanted.iter().any(|(file, _)| *file == video.file));
    let stopped = kept.len() < before;
    for (file, place) in wanted {
        let video = match kept.iter().position(|video| video.file == file) {
            Some(at) => {
                let mut video = kept.remove(at);
                video.move_to(place, quiet);
                Some(video)
            }
            None => open(file, place),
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
        let made = open_box(Path::new("/x/none.mkv"), true, volume(None, false, place));
        let Ok(player) = made else {
            assert!(
                !(cfg!(target_os = "linux") && std::env::var_os("GITHUB_ACTIONS").is_some()),
                "the Linux job installs FFmpeg"
            );
            println!("skipped: this computer has no FFmpeg");
            return None;
        };
        Some(BoxVideo { file: "none.mkv".to_owned(), player, place })
    }

    /// The room heard a video that only a stage screen's layout shows, once the system's player had
    /// failed on it and FFmpeg played it instead.
    #[test]
    fn a_stage_screens_video_stays_silent_when_ffmpeg_takes_over() {
        let Some(mut stage) = playing_in(Place::StageBox) else { return };
        assert_eq!(stage.player.volume(), 0.0);
        stage.go_to_ffmpeg(Path::new("/x/none.mkv"), false).unwrap();
        assert!(stage.player.playing());
        assert_eq!(stage.player.volume(), 0.0, "FFmpeg's player is as silent as the one before it");

        let Some(mut slide) = playing_in(Place::SlideBox) else { return };
        slide.go_to_ffmpeg(Path::new("/x/none.mkv"), false).unwrap();
        assert_eq!(slide.player.volume(), 1.0, "the slide's is heard");
        slide.go_to_ffmpeg(Path::new("/x/none.mkv"), true).unwrap();
        assert_eq!(slide.player.volume(), 0.0, "not on a quiet run");
    }

    /// The slide with the video goes, and a stage screen's layout has the same one: it plays on
    /// there, and the room no longer hears it. It is heard again once a slide shows it.
    #[test]
    fn a_video_playing_on_is_heard_only_while_the_slide_has_it() {
        let Some(slide) = playing_in(Place::SlideBox) else { return };
        let file = slide.file.clone();
        let mut playing = vec![slide];
        let mut bring = |on_slide: &[&String], on_stage: &[&String]| {
            let named = |files: &[&String]| files.iter().map(|file| (*file).clone()).collect();
            let wanted = boxes(named(on_slide), named(on_stage));
            let stopped = bring_to(&mut playing, wanted, false, |_, _| panic!("it is playing already"));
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
            muted,
            end_action: sp_model::VideoEnd::Loop,
            in_playlist: false,
            settings: sp_model::VideoSettings::default(),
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
        crate::tests::assert_box_video_formats("slide-box", |path, with_ffmpeg| open_box(path, with_ffmpeg, 0.0));
    }
}
