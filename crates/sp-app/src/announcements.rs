//! The Announcements layer: something that goes round by itself over the slides and media, and
//! under props and messages, until it is cleared or a slide goes on screen. Anything that loops
//! can be on it:
//!
//! - a song, its slides in turn (each for its Go to Next time, or 8 seconds), round to the first;
//! - a picture from the media bin, which stays;
//! - a video from the media bin, which loops;
//! - a media playlist, its pictures (each for its time: its own in the playlist, the playlist's,
//!   or 8 seconds) and videos (to their end) in turn, round and round, past any item switched
//!   off in it; one video alone loops.
//!
//! A picture or a video is a slide of one box filling the screen, drawn as its media bin item
//! is set to fill it (on black, which covers what is under the layer). A video's pictures are
//! shown in its box as they come, as a video in a box on a slide is.
//!
//! A slide going on screen (a song's, a Bible verse, a playlist item's: by a click, a key, Enter,
//! `sp`, a macro or a slide's action) takes the announcements off every screen that shows
//! slides, and they stay off until someone starts them again (Announce, a macro step,
//! `sp announce`): clearing the slide doesn't bring them back. A lobby screen showing
//! announcements and no slides keeps them; with none, the layer stops. A picture or video on
//! the media layer, a prop, a message or a timer leaves them on.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sp_model::{MediaItem, Slide, Theme, Uuid, VideoEnd};

use crate::followed::OnLayer;
use crate::i18n::{t, tf};
use crate::media::AfterItem;
use crate::output::{Announcement, OutputMsg};
use crate::video_sound::{self, Place};
use crate::video_wait::{Next, Waited};

/// The wait for a player's first picture, asked for at `asked`: none when it is there already.
fn first_picture_wait(player: &sp_video::Player, asked: Instant) -> Option<crate::video_wait::FirstPicture> {
    (!player.ready()).then(|| crate::video_wait::FirstPicture::new(asked, crate::video_wait::limit()))
}

fn announcement_end_action(item: &MediaItem) -> VideoEnd {
    item.video.end_action.unwrap_or(VideoEnd::Loop)
}

fn announcement_video_player(item: &MediaItem, looping: bool, volume: f32) -> Result<sp_video::Player, String> {
    let begin = sp_video::Begin { looping, range: crate::video_range(item.video) };
    video_sound::open(&item.path, crate::lend_announced(), begin, volume)
}

/// The layer's video opened a second time, to lend its pictures the other way
/// (`App::tick_announcement_relend`): silent and paused at `at`, a place ahead of the one
/// playing, which reaches it at `due`.
pub struct Relend {
    player: sp_video::Player,
    lend: sp_video::Lend,
    at: f64,
    due: Instant,
    opened: Instant,
    /// It waits at the video's start for the playing one to reach its end (`relend_at`): the
    /// end's place.
    across: Option<f64>,
    /// Where the playing one was when last looked at, and whether it has gone round its end
    /// since the copy was opened.
    seen: (f64, Instant),
    gone_round: bool,
}

/// How far ahead of the playing video its second copy waits at first, in seconds; and at most.
const RELEND_AHEAD: f64 = 2.0;
const RELEND_AHEAD_MOST: f64 = 12.0;
/// How long after the playing video has passed the place a second copy may still take over
/// there (the picture then steps back by that much, once), in seconds.
const RELEND_LATE: f64 = 0.25;
/// How many times a second copy is opened for one video on the layer: one that keeps coming
/// too late is given up, and the video goes on as it plays.
const RELEND_TRIES: u8 = 3;

/// Where a second copy of the layer's video waits: `ahead` seconds past `position`; at its
/// `start`, for a video that loops and would be past its `end` by then, and how long until
/// that end: the copy takes over as the playing one reaches its end, so the take-over is the
/// going round itself. `None` for one that does not loop and ends before: it plays out as it
/// is.
///
/// (A copy that waited some way past the start, for when the playing one would be there by
/// the clock, took over while the playing one still stood at its end waiting to be started
/// again, or was a second in: 5 of 24 take-overs on a Raspberry Pi 4 jumped so, after the
/// picture had stood up to 2 s.)
fn relend_at(position: f64, ahead: f64, start: f64, end: Option<f64>, looping: bool) -> Option<(f64, f64, bool)> {
    let at = position + ahead;
    match end {
        Some(end) if at >= end - RELEND_LATE => {
            (looping && end > start).then(|| (start, (end - position).max(0.0), true))
        }
        _ => Some((at, ahead, false)),
    }
}

/// How long before the end of a video that plays to its end once and is then started again
/// from its start (one that took over part way: FFmpeg takes only a run from the start round
/// by itself) a second copy is opened at its start, to take over there as it ends, in
/// seconds. Started again at its end, the picture stood there until the new start's first
/// picture came: 2 to 2.5 s on a Raspberry Pi 4 with three videos open.
const RELEND_ROUND_LEAD: f64 = 4.0;

/// How far ahead of the place a second copy would wait at a key picture is looked for, in
/// seconds. (Its first picture then comes as soon as FFmpeg has started: nothing before it
/// is decoded.) And how long the answer is waited for: past it the copy waits at a place of
/// its own.
const RELEND_KEY_WITHIN: f64 = 8.0;
const RELEND_KEYS_SAID_WITHIN: Duration = Duration::from_secs(3);

/// A video's key pictures ahead, being asked of ffprobe on a thread of its own
/// ([`RelendKeys::ask`]): asked on the app's own thread, the answer held it 2 s on a
/// Raspberry Pi 4 with three videos open (0.2 s on a Pi 5 at rest).
pub struct RelendKeys {
    since: Instant,
    said: std::sync::mpsc::Receiver<Vec<f64>>,
}

impl RelendKeys {
    /// Asks for the key pictures of the video at `path` from `from` seconds in.
    fn ask(path: &std::path::Path, from: f64) -> Option<RelendKeys> {
        let (say, said) = std::sync::mpsc::channel();
        let path = path.to_owned();
        let asking = move || {
            let _ = say.send(sp_video::key_pictures(&path, from, 2.0 * RELEND_KEY_WITHIN));
        };
        std::thread::Builder::new().name("key pictures".to_owned()).spawn(asking).ok()?;
        Some(RelendKeys { since: Instant::now(), said })
    }

    /// The answer, once it is there or has been waited for long enough (then none).
    fn answer(&self) -> Option<Vec<f64>> {
        match self.said.try_recv() {
            Ok(keys) => Some(keys),
            Err(std::sync::mpsc::TryRecvError::Empty) if self.since.elapsed() < RELEND_KEYS_SAID_WITHIN => None,
            Err(_) => Some(Vec::new()),
        }
    }
}

/// The key picture a second copy waits at: the first of `keys` (in order) at least `least`
/// seconds past `position`, and before the video's `end`. `None` when there is none (the
/// video goes round its end first, or nothing is known of its key pictures): the copy then
/// waits at a place of its own ([`relend_at`]), decoded from the key picture before it.
///
/// A copy sought part way between two key pictures decodes everything from the one before:
/// on a Raspberry Pi 4 with two more videos playing that took 5 to 10 s for a 1080p60 video,
/// so it came too late three times over and never took over.
///
/// The place is the key picture's time rounded **up** to a thousandth of a second, as FFmpeg
/// is told it: told 7.033 for a key picture at 7.033333, it starts from the key picture
/// before (5.05) and decodes the two seconds between, 0.87 s against 0.26 s for one picture
/// on a Raspberry Pi 5 at rest.
fn relend_at_key(keys: &[f64], position: f64, least: f64, end: Option<f64>) -> Option<f64> {
    let before_end = |key: f64| end.is_none_or(|end| key < end - RELEND_LATE);
    let key = keys.iter().copied().find(|key| *key >= position + least && before_end(*key))?;
    Some((key * 1000.0).ceil() / 1000.0)
}

/// How far ahead the next copy waits, after one whose first picture took `took` seconds to
/// come, too late: a quarter longer than that and three quarters of a second. (A video's
/// first picture part way in takes as long as decoding from the key picture before it: on a
/// Raspberry Pi 4 with two more videos playing, 1 to 5 s for a 1080p60 one.)
fn relend_ahead_after(took: f64) -> f64 {
    (took * 1.25 + 0.75).clamp(RELEND_AHEAD, RELEND_AHEAD_MOST)
}

/// How long until the playing video reaches the place `at` where its copy waits, in seconds
/// (negative once past): always by the video's own place `position`, which says where the
/// video is even after a stall, never by the clock. For a copy that waits at the start for
/// the playing one to go round (`across`: the end's place, and whether the playing one has
/// gone round since), until the end; nothing once it stands there; and past by as far as the
/// playing one is in again once it has gone round.
fn relend_due_in(at: f64, position: f64, across: Option<(f64, bool)>) -> f64 {
    match across {
        Some((end, false)) => (end - position).max(0.0),
        _ => at - position,
    }
}

/// Whether the playing video's place moved as no playing does between two looks `apart`
/// seconds from each other (`before`, `now`): back by half a second or more, or a second
/// further on than the time between. It was sought, or went round its end.
fn relend_place_jumped(before: f64, now: f64, apart: f64) -> bool {
    now <= before - 0.5 || now > before + apart + 1.0
}

/// What is done about a second copy of the layer's video (`App::tick_announcement_relend`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RelendStep {
    Nothing,
    /// The screens would take the video's pictures another way than it lends them: open it again.
    Open,
    Wait,
    /// The playing video is where the second copy waits with its picture: it takes over.
    Swap,
    /// No longer wanted: closed.
    LetGo,
    /// Its picture came after the playing video had passed its place: closed, and how long
    /// the picture took says how far ahead the next one waits.
    Late,
}

/// What [`relend_step`] goes by.
#[derive(Clone, Copy)]
struct RelendRoad {
    /// The screens would take the pictures another way than the playing video lends them, and
    /// some screen shows the layer.
    other_wanted: bool,
    /// The video plays (not paused, its first picture has come, no file is lined up after it).
    playing: bool,
    /// How many second copies were opened for it so far.
    tries: u8,
    /// A second copy is open: whether it lends as the screens want now, whether its picture
    /// has come, how long until the playing video reaches its place (negative once past), and
    /// how long it has been open.
    copy: Option<(bool, bool, f64, f64)>,
}

/// A video is opened a second time only while it plays, and takes over only with its picture
/// there and the playing one at its place: never earlier (the picture would jump ahead), and
/// not more than [`RELEND_LATE`] after. One whose picture has not come by then is closed at
/// once: waited for until it came (to learn how long a picture takes), it held two of a
/// Raspberry Pi 4's four processors for 11 s each of three times, and still never took over.
fn relend_step(road: RelendRoad) -> RelendStep {
    match road.copy {
        None if road.other_wanted && road.playing && road.tries < RELEND_TRIES => RelendStep::Open,
        None => RelendStep::Nothing,
        Some((wanted, ..)) if !wanted || !road.other_wanted || !road.playing => RelendStep::LetGo,
        Some((.., due_in, _)) if due_in < -RELEND_LATE => RelendStep::Late,
        Some((_, true, due_in, _)) if due_in <= 0.0 => RelendStep::Swap,
        Some(_) => RelendStep::Wait,
    }
}

/// Something asked to play on the Announcements layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Announce {
    /// A song, by its place among the presentations.
    Song(usize),
    /// A picture or a video from the media bin, by its id.
    Media(Uuid),
    /// A media playlist, by its id.
    MediaPlaylist(Uuid),
}

/// How long an announcement slide stays up when nothing says otherwise (a picture in a media
/// playlist: `media::PICTURE_SECONDS`, the same).
pub const SECONDS: Duration = Duration::from_secs(8);

/// What plays on the Announcements layer now.
pub struct Announcing {
    pub what: Announce,
    /// The song's slide shown, or the place in the media playlist.
    pub at: usize,
    /// The media bin item shown, for a picture, a video or a media playlist.
    pub item: Option<Uuid>,
    pub since: Instant,
    pub shown: Announcement,
    /// The video playing, when the item shown is one.
    pub video: Option<sp_video::Player>,
    /// How that video lends its pictures (`crate::lend_announced` as it was opened).
    pub lend: sp_video::Lend,
    /// The same video opened again to lend them the other way, until it takes over; and how
    /// many times one was opened (`App::tick_announcement_relend`).
    pub relend: Option<Relend>,
    /// The video's key pictures ahead, asked for before such a copy is opened.
    pub relend_keys: Option<RelendKeys>,
    pub relend_tries: u8,
    /// The video playing took over part way in (a second copy did): it plays to its end once,
    /// and a copy opened at its start takes over there (`RELEND_ROUND_LEAD`).
    pub took_over: bool,
    /// How far ahead of the playing video the next such copy waits, in seconds.
    pub relend_ahead: f64,
    /// The wait for that video's first picture, while it is on (see `video_wait`): the layer
    /// shows the video's still meanwhile, and past the limit the operator is told.
    pub first_picture: Option<crate::video_wait::FirstPicture>,
    /// False once a slide has gone on screen (see the module's notes).
    pub on_slide_screens: bool,
    /// How long the video has played toward a time of its own in its media playlist.
    pub video_time: crate::media::VideoTime,
}

/// The picture or video the layer shows, as the window shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    /// Its media bin item.
    pub item: Uuid,
    /// Its video, how far in and how it plays, when it is one.
    pub video: Option<crate::home::VideoLive>,
    /// False once a slide has taken the layer off the screens that show slides, so that only a
    /// lobby screen shows it.
    pub over_slides: bool,
}

impl Announcing {
    /// The song on the layer, if a song is.
    pub fn song(&self) -> Option<usize> {
        match self.what {
            Announce::Song(song) => Some(song),
            Announce::Media(_) | Announce::MediaPlaylist(_) => None,
        }
    }
}

/// What has been chosen to play on the Announcements layer, so that a picture, video or media
/// playlist among it plays there when it is clicked: what plays there now, or last played there
/// (it stays chosen after a clear, or a slide taking it off); what the macros' steps play there
/// (a start-up macro's loop among them); and the media playlist that follows Canva Sync's folder
/// (the church's announcements video). `canva` is that folder.
fn chosen<'a>(
    last: Option<Announce>,
    macros: &'a [crate::macros::Macro],
    playlists: &'a [crate::media::Playlist],
    canva: &'a Path,
) -> impl Iterator<Item = Announce> + 'a {
    use sp_model::{Announced, ShowAction};
    let steps = macros.iter().flat_map(|made| &made.actions).filter_map(|action| match action {
        ShowAction::Announce { what: Announced::Media { id } } => Some(Announce::Media(*id)),
        ShowAction::Announce { what: Announced::MediaPlaylist { id } } => Some(Announce::MediaPlaylist(*id)),
        _ => None,
    });
    let canva = playlists
        .iter()
        .filter(move |playlist| playlist.folder.as_deref().is_some_and(|folder| same_folder(folder, canva)))
        .map(|playlist| Announce::MediaPlaylist(playlist.id));
    last.into_iter().chain(steps).chain(canva)
}

/// The folder Canva Sync puts the video in, by its full path when it is there.
fn canva_folder() -> std::path::PathBuf {
    let folder = crate::canva::folder();
    folder.canonicalize().unwrap_or(folder)
}

/// Whether a folder a media playlist follows is `canva` (by its full path when it is there: one
/// chosen from the command line is kept by its full path).
fn same_folder(folder: &Path, canva: &Path) -> bool {
    folder == canva || folder.canonicalize().is_ok_and(|full| full == canva)
}

/// What a click on a picture or video of the media bin plays on the Announcements layer, when it
/// belongs to the announcements (see [`chosen`]): the item itself, or a media playlist it is in,
/// from it. `None` puts it on the media layer, as usual.
fn of_media(
    item: &sp_model::MediaItem,
    last: Option<Announce>,
    macros: &[crate::macros::Macro],
    playlists: &[crate::media::Playlist],
    canva: &Path,
) -> Option<(Announce, Option<Uuid>)> {
    if item.ndi.is_some() {
        return None;
    }
    let holds = |id: Uuid| playlists.iter().any(|playlist| playlist.id == id && playlist.has(&item.path));
    chosen(last, macros, playlists, canva)
        .find(|what| match what {
            Announce::Media(id) => *id == item.id,
            Announce::MediaPlaylist(id) => holds(*id),
            Announce::Song(_) => false,
        })
        .map(|what| (what, Some(item.id)))
}

/// What a click on a picture or video of the media bin (in the media strip or a playlist) plays
/// on the Announcements layer, when it belongs to the announcements; `None` for the media layer.
pub fn for_media(state: &crate::home::HomeState, item: &sp_model::MediaItem) -> Option<(Announce, Option<Uuid>)> {
    of_media(item, last_announced(state), &state.macros, &state.media_playlists, &canva_folder())
}

/// The same for one clicked in the media strip. With a media playlist shown there that always
/// plays on the Announcements layer ([`crate::media::Playlist::announce`]), it is that playlist,
/// from the item clicked. The mark counts there only, where the strip says it in words: the same
/// picture clicked in All Media, or by itself in a playlist, goes where it always went.
pub fn in_the_strip(state: &crate::home::HomeState, item: &sp_model::MediaItem) -> Option<(Announce, Option<Uuid>)> {
    let shown = state.media_playlist_shown.and_then(|id| state.media_playlists.iter().find(|list| list.id == id));
    shown
        .filter(|list| list.announce && item.ndi.is_none() && list.has(&item.path))
        .map(|list| (Announce::MediaPlaylist(list.id), Some(item.id)))
        .or_else(|| for_media(state, item))
}

/// Whether a media playlist is set to always play on the Announcements layer
/// ([`crate::media::Playlist::announce`]): however it is started, it plays there.
pub fn always_announced(playlists: &[crate::media::Playlist], id: Uuid) -> bool {
    playlists.iter().any(|list| list.id == id && list.announce)
}

/// The same for a media playlist clicked in a playlist, or started by the keys: it plays round on
/// the Announcements layer when it is set to, or it belongs to the announcements;
/// `None` for the media layer.
pub fn for_media_playlist(state: &crate::home::HomeState, id: Uuid) -> Option<(Announce, Option<Uuid>)> {
    if always_announced(&state.media_playlists, id) {
        return Some((Announce::MediaPlaylist(id), None));
    }
    of_playlist(id, last_announced(state), &state.macros, &state.media_playlists, &canva_folder())
}

/// A media playlist no longer always plays on the Announcements layer. That it played there this
/// run would keep sending its clicks there (see [`chosen`]), so it is forgotten: at once, or, while
/// it plays there now, once it has left the layer, or a slide has taken it off all but a lobby
/// screen (until then a click goes on in what the audience sees).
pub fn clicks_let_go(state: &mut crate::home::HomeState, id: Uuid) {
    if state.announced_last != Some(Announce::MediaPlaylist(id)) {
        return;
    }
    if plays_playlist(state, id) {
        state.announced_let_go = Some(id);
    } else {
        state.announced_last = None;
    }
}

/// Whether a media playlist let go of ([`clicks_let_go`]) plays on the layer still, over the slides:
/// not one that a slide took off all but a lobby screen, which would go over that slide again.
fn let_go_and_up(state: &crate::home::HomeState, id: Uuid) -> bool {
    state.announced_let_go == Some(id) && plays_playlist(state, id) && !state.announced_in_lobby_only
}

/// What last played on the layer this run, less a media playlist let go of since
/// ([`clicks_let_go`]) that isn't over the slides any more.
pub fn last_announced(state: &crate::home::HomeState) -> Option<Announce> {
    state.announced_last.filter(|last| match last {
        Announce::MediaPlaylist(id) => state.announced_let_go != Some(*id) || let_go_and_up(state, *id),
        Announce::Song(_) | Announce::Media(_) => true,
    })
}

/// Whether the media playlist on the layer went there because it is set to always play there, so
/// that `media-playlist stop` ends it, as `media-playlist play` started it: one set to it now, or
/// until it was let go of while it played.
pub fn stops_as_a_playlist(state: &crate::home::HomeState) -> bool {
    match &state.announcement_live {
        Some((Announce::MediaPlaylist(id), _)) => {
            always_announced(&state.media_playlists, *id) || state.announced_let_go == Some(*id)
        }
        _ => false,
    }
}

/// Whether a media playlist started now (Play This Playlist, `media-playlist play`) plays on the
/// Announcements layer: one set to always play there, or one let go of that plays there still
/// ([`let_go_and_up`]), which would else go round behind the words too.
pub fn starts_announced(state: &crate::home::HomeState, id: Uuid) -> bool {
    always_announced(&state.media_playlists, id) || let_go_and_up(state, id)
}

/// The media playlist on the layer now, by name, and whether `media-playlist stop` ends it there
/// ([`stops_as_a_playlist`]).
pub fn playlist_up(state: &crate::home::HomeState) -> Option<(&str, bool)> {
    let Some((Announce::MediaPlaylist(id), _)) = &state.announcement_live else { return None };
    let list = state.media_playlists.iter().find(|list| list.id == *id)?;
    Some((list.name.as_str(), stops_as_a_playlist(state)))
}

/// What a click on a media playlist plays on the Announcements layer, when it belongs to the
/// announcements (see [`chosen`]).
fn of_playlist(
    id: Uuid,
    last: Option<Announce>,
    macros: &[crate::macros::Macro],
    playlists: &[crate::media::Playlist],
    canva: &Path,
) -> Option<(Announce, Option<Uuid>)> {
    let what = Announce::MediaPlaylist(id);
    chosen(last, macros, playlists, canva).any(|chosen| chosen == what).then_some((what, None))
}

/// Whether the Announcements layer shows this media bin item now (the media strip rings it, a
/// playlist lights it, as for the media layer).
pub fn shows_item(state: &crate::home::HomeState, id: Uuid) -> bool {
    state.announcement_media.as_ref().is_some_and(|shown| shown.item == id)
}

/// Whether the Announcements layer plays this media playlist now.
pub fn plays_playlist(state: &crate::home::HomeState, id: Uuid) -> bool {
    state.announcement_live.as_ref().is_some_and(|(what, _)| *what == Announce::MediaPlaylist(id))
}

/// Whether the layer shows what a click asks for already, over the slides (the item clicked, or
/// any of a media playlist's when no item was): then the click changes nothing, as a click on the
/// picture behind the words changes nothing, and a video isn't started again.
fn shows_already(on: Option<(Announce, Option<Uuid>, bool)>, what: Announce, from: Option<Uuid>) -> bool {
    on.is_some_and(|(playing, item, over_slides)| over_slides && playing == what && (from.is_none() || from == item))
}

/// True when a screen that is in use shows announcements and no slides (a lobby screen), so
/// the layer goes on for it after a slide goes on screen.
pub fn lobby_screen(screens: &[crate::screens::Screen]) -> bool {
    screens.iter().any(|screen| {
        screen.kind == crate::screens::Kind::Audience
            && !screen.is_off()
            && screen.look.announcements
            && !screen.look.slides
            && screen.look.key_of.is_none()
    })
}

/// Said once a run, the first time a slide takes the announcements off.
static OFF_SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A song's slide as the layer shows it: the slide itself, never the media it puts on screen
/// (the layer runs no slide's actions). One that is only media (`Slide::media_alone`) is here
/// the empty slide it is without it, so it names the layout its theme gives a slide of words:
/// the theme's background still covers what is under the layer, as an announcement takes the
/// screen. (Left to the theme, it would get Blank, which is for where its media is shown.)
fn song_slide(slide: &Slide, theme: &Theme) -> Slide {
    let mut shown = slide.clone();
    if shown.template.is_none() && shown.media_alone() {
        shown.template = theme.template_for_words(slide).map(|template| template.id);
    }
    shown
}

/// The theme pictures and videos are drawn with on the layer: black behind them, so a picture
/// fitted inside the screen has black bars, not the slides showing through.
fn media_theme() -> Arc<Theme> {
    Arc::new(Theme { background: Some(sp_model::Rgba::BLACK), background_picture: None, ..Theme::builtin() })
}

/// A slide of one box filling the screen, showing a file as it is set to fill it.
pub fn media_slide(file: &str, name: &str, fit: sp_model::ImageFit) -> Slide {
    let mut object = sp_model::Object::image(file.to_owned(), name.to_owned(), 16, 9);
    object.frame = Some(sp_model::WHOLE_SLIDE);
    object.kind = sp_model::ObjectKind::image(file.to_owned(), None, fit);
    Slide::new(vec![object])
}

/// How a slide that is [`media_slide`] of `file` fills the screen with it; `None` for any
/// other slide. Such a slide shows the file alone, on the layer's black.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn whole_media(slide: &Slide, file: &str) -> Option<sp_model::ImageFit> {
    let [object] = slide.objects.as_slice() else { return None };
    match &object.kind {
        sp_model::ObjectKind::Image { file: shown, fit, .. }
            if shown == file && object.frame == Some(sp_model::WHOLE_SLIDE) =>
        {
            Some(*fit)
        }
        _ => None,
    }
}

/// A [`media_slide`] with its file filling the screen as `fit` says; `None` when it does already.
fn refitted(slide: &Slide, fit: sp_model::ImageFit) -> Option<Slide> {
    let mut slide = slide.clone();
    let mut changed = false;
    for object in &mut slide.objects {
        if let sp_model::ObjectKind::Image { fit: was, .. } = &mut object.kind {
            changed |= std::mem::replace(was, fit) != fit;
        }
    }
    changed.then_some(slide)
}

/// What is said of a media playlist started with nothing in it that can be shown.
pub fn nothing_to_play() -> &'static str {
    t("tools.announce.playlist_empty", "That media playlist has nothing in it to play.")
}

/// The slide of a song that follows `after` on the layer: the next one that is on, round to the
/// first after the last.
fn next_slide_round(song: &sp_model::Presentation, after: Option<usize>) -> Option<usize> {
    let enabled: Vec<usize> =
        song.slides().enumerate().filter(|(_, (_, slide))| slide.enabled).map(|(at, _)| at).collect();
    let start = after.map_or(0, |after| after + 1);
    enabled.iter().copied().find(|at| *at >= start).or_else(|| enabled.first().copied())
}

fn slide_gone() -> String {
    t("tools.announce.slide_gone", "That slide isn\u{2019}t in the presentation any more.").to_owned()
}

/// Where a song asked to play on the layer from its slide `from` starts, by the slide's place in
/// it. Else why it can't, in words.
fn slide_to_start(song: &sp_model::Presentation, from: Uuid) -> Result<usize, String> {
    match song.slides().enumerate().find(|(_, (_, slide))| slide.id == from) {
        Some((at, (_, slide))) if slide.enabled => Ok(at),
        Some(_) => Err(t("tools.announce.slide_off", "That slide is disabled. Enable it first.").to_owned()),
        None => Err(slide_gone()),
    }
}

/// The name a file's box shows it under on the layer: its path, so a file not read yet is read
/// for the screens as any picture on a slide is.
fn shown_name(path: &std::path::Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Carries out a clear that takes the Announcements layer off (its own, or Clear All) on what
/// the app knows of it: what plays there (`announcing`) and what the window calls it (`live`).
/// Returns whether there was anything to take off: the screens may hold the layer (`on_screens`,
/// what they were last sent) whatever the other two say, and a clear never leaves it there.
pub(crate) fn clear_layer<A>(
    announcing: &mut Option<A>,
    live: &mut Option<(Announce, String)>,
    on_screens: bool,
    command: &sp_engine::Command,
) -> bool {
    use sp_engine::{Command, Layer};
    if !matches!(command, Command::ClearAll | Command::Clear(Layer::Announcements)) {
        return false;
    }
    let (playing, named) = (announcing.take().is_some(), live.take().is_some());
    playing || named || on_screens
}

impl crate::App {
    /// Starts something on the Announcements layer, or stops it, as the window or a macro asked.
    /// Returns false when what was asked to play there was refused.
    pub(crate) fn handle_announcement(&mut self) -> bool {
        let Some(state) = self.running.as_mut().map(|r| &mut r.home_state) else { return false };
        let (asked, clicked) = (state.announcement_request.take(), state.announcement_click.take());
        let started = match asked {
            Some(Some(what)) => self.start_announcement(what, None).is_ok(),
            Some(None) => {
                self.apply(vec![sp_engine::Command::Clear(sp_engine::Layer::Announcements)]);
                true
            }
            None => true,
        };
        if let Some((what, from)) = clicked {
            // A refusal is said in the window.
            let _ = self.announce_clicked(what, from);
        }
        started
    }

    pub(crate) fn announcement_playlist_media(&self, id: Uuid, all: bool) -> Vec<usize> {
        let layer = OnLayer::Announcements;
        let mut items = if all { self.playlist_media_all_on(id, layer) } else { self.playlist_media_on(id, layer) };
        items.retain(|&at| self.show.media()[at].ndi.is_none());
        items
    }

    fn announcement_playlist_has_others(&self, id: Uuid, shown: usize) -> bool {
        let (items, all) = (self.announcement_playlist_media(id, false), self.announcement_playlist_media(id, true));
        crate::media::Round { items: &items, all: &all, at: 0, shown }.others()
    }

    /// Plays on the layer what a click on a picture, video or media playlist that belongs to the
    /// announcements asked for (a media playlist from the item clicked, when one was), unless the
    /// layer shows it already (one that failed there is tried anew). Refused, it says why, and returns it.
    pub(crate) fn announce_clicked(&mut self, what: Announce, from: Option<Uuid>) -> Result<(), String> {
        let on = self.announcing.as_ref().map(|on| (on.what, on.item, on.on_slide_screens));
        let failed = self.announcing.as_ref().is_some_and(|on| on.video.is_none())
            && self
                .shown_on(OnLayer::Announcements)
                .is_some_and(|item| from == Some(item.id) && self.failed_to_play(&item.path));
        if !failed && shows_already(on, what, from) {
            self.only_on_the_layer(what);
            return Ok(());
        }
        self.start_announcement(what, from)
    }

    /// Puts something on the Announcements layer in place of what was there: a media playlist from
    /// its item `from`, or a song from its slide `from`, when there is one. Refused, it
    /// changes nothing (what plays there goes on), says why, and returns it.
    fn start_announcement(&mut self, what: Announce, from: Option<Uuid>) -> Result<(), String> {
        match self.place_to_announce(what, from) {
            Ok((at, first)) => {
                // Asked for, it is tried anew, though playing it had failed.
                if !matches!(what, Announce::Song(_))
                    && let Some(path) = self.show.media().get(first).map(|item| item.path.clone())
                {
                    self.let_failure_go(&path);
                }
                // A fresh start, so it is over the slides again.
                self.announcing = None;
                self.rounds_failed[OnLayer::Announcements as usize].start_over();
                self.forget_failures_gone();
                match what {
                    Announce::Song(song) => self.show_announcement_slide(song, first),
                    Announce::Media(_) | Announce::MediaPlaylist(_) => self.show_media_announcement(what, at, first),
                }
                self.only_on_the_layer(what);
                Ok(())
            }
            Err(said) => {
                let asked = match (what, from) {
                    (Announce::Media(id), _) | (Announce::MediaPlaylist(_), Some(id)) => Some(id),
                    _ => None,
                };
                let item = self.show.media().iter().find(|item| Some(item.id) == asked);
                if let Some(running) = self.running.as_mut() {
                    if let Some(item) = item {
                        running.home_state.asked_for_refused(item);
                    }
                    running.home_state.notices.refuse(said.clone());
                    running.home_window.request_redraw();
                }
                Err(said)
            }
        }
    }

    /// A media playlist set to always play on the layer, which has just taken it, no longer goes round
    /// behind the words, as it did when it was set to so meanwhile: one round, on one layer. What it
    /// shows there stays up, as at Stop.
    fn only_on_the_layer(&mut self, what: Announce) {
        let Announce::MediaPlaylist(id) = what else { return };
        let set =
            self.running.as_ref().is_some_and(|running| always_announced(&running.home_state.media_playlists, id));
        if set && self.media_cycle.as_ref().is_some_and(|cycle| cycle.playlist == id) {
            self.stop_media_playlist_as_asked();
        }
    }

    /// Where `what` starts (a media playlist from its item `from`, a song from its slide `from`):
    /// its place in the media playlist, and what [`Self::first_to_announce`] gives. Else why it
    /// can't play, in words.
    pub(crate) fn place_to_announce(&self, what: Announce, from: Option<Uuid>) -> Result<(usize, usize), String> {
        if let (Announce::Song(song), Some(from)) = (what, from) {
            // One switched off is refused, as the round passes over it: another is not what was
            // asked for.
            let song = self.show.presentations().get(song);
            return song.map_or(Err(slide_gone()), |song| slide_to_start(song, from)).map(|at| (0, at));
        }
        if let (Announce::MediaPlaylist(id), Some(from)) = (what, from)
            && let Some(index) = self.show.media().iter().position(|have| have.id == from)
        {
            // One missing, or that can't be read, is refused: another of the playlist is not what
            // was asked for.
            let item = &self.show.media()[index];
            if let Some(why) = self.running.as_ref().and_then(|r| r.home_state.announcement_refusal(item)) {
                return Err(why);
            }
            let (items, all) =
                (self.announcement_playlist_media(id, false), self.announcement_playlist_media(id, true));
            // One switched off in the playlist is shown when it is clicked, as any of its items
            // is; the playlist then goes on past it.
            let place = items.iter().position(|at| *at == index).or_else(|| all.contains(&index).then_some(0));
            if let Some(at) = place {
                return Ok((at, index));
            }
        }
        self.first_to_announce(what).map(|first| (0, first))
    }

    /// What the layer would show first of `what`: a song's slide, or a place in the media bin.
    /// Else why it can't play, in words.
    fn first_to_announce(&self, what: Announce) -> Result<usize, String> {
        let said = match what {
            Announce::Song(song) => match self.next_announcement_slide(song, None) {
                Some(first) => return Ok(first),
                None => t("tools.announce.no_slide", "That presentation has no slide that is on.").to_owned(),
            },
            Announce::Media(id) => match self.show.media().iter().position(|item| item.id == id) {
                Some(index) => {
                    let item = &self.show.media()[index];
                    // One missing, or that can't be read, isn't shown: said, as a click on it is.
                    match self.running.as_ref().and_then(|running| running.home_state.announcement_refusal(item)) {
                        _ if item.ndi.is_some() => tf(
                            "tools.announce.input",
                            "{name} is a video input; it can\u{2019}t play on the Announcements layer.",
                            &[("name", &item.name)],
                        ),
                        Some(why) => why,
                        None => return Ok(index),
                    }
                }
                None => {
                    t("tools.announce.media_gone", "That picture or video isn't in the media bin any more.").to_owned()
                }
            },
            Announce::MediaPlaylist(id) => match self.announcement_playlist_media(id, false).first() {
                Some(first) => return Ok(*first),
                None => nothing_to_play().to_owned(),
            },
        };
        Err(said)
    }

    /// The slide that follows `after` on the Announcements layer: the next one that is on, round
    /// to the first after the last. `None` when the song has no slide that is on.
    fn next_announcement_slide(&self, song: usize, after: Option<usize>) -> Option<usize> {
        next_slide_round(self.show.presentations().get(song)?, after)
    }

    /// Puts one slide of a song on the Announcements layer.
    fn show_announcement_slide(&mut self, song: usize, slide: usize) {
        let Some((_, shown)) = self.show.presentations().get(song).and_then(|s| s.slide(slide)) else {
            self.apply(vec![sp_engine::Command::Clear(sp_engine::Layer::Announcements)]);
            return;
        };
        let theme = self.theme_of(song).clone();
        let on_slide_screens = self.still_on_slide_screens(Announce::Song(song));
        let shown = Announcement { slide: Arc::new(song_slide(shown, &theme)), theme, video: None, on_slide_screens };
        let title = self.show.presentations().get(song).map_or_else(String::new, |s| s.title.clone());
        if self.announcing.as_ref().is_none_or(|was| was.what != Announce::Song(song)) {
            crate::applog::event("announcements", &format!("playing {title}"));
        }
        self.send_announcement(Announce::Song(song), &shown, title);
        self.announcing = Some(Announcing {
            what: Announce::Song(song),
            at: slide,
            item: None,
            since: Instant::now(),
            shown,
            video: None,
            first_picture: None,
            on_slide_screens,
            lend: crate::lend_announced(),
            relend: None,
            relend_keys: None,
            relend_tries: 0,
            took_over: false,
            relend_ahead: RELEND_AHEAD,
            video_time: crate::media::VideoTime::default(),
        });
        self.refresh_preview(crate::PreviewChange::AtOnce);
    }

    /// Puts a picture or a video from the media bin (the item at `index`) on the Announcements
    /// layer, for `what` (the item itself, or a media playlist at its place `at`). A video
    /// plays, looping unless a media playlist of several items goes on after it.
    pub(crate) fn show_media_announcement(&mut self, what: Announce, at: usize, index: usize) {
        let Some(item) = self.show.media().get(index).filter(|item| item.ndi.is_none()).cloned() else {
            self.apply(vec![sp_engine::Command::Clear(sp_engine::Layer::Announcements)]);
            return;
        };
        let name = shown_name(&item.path);
        let slide = Arc::new(media_slide(&name, &item.name, item.fit));
        let many = match what {
            Announce::MediaPlaylist(id) => self.announcement_playlist_has_others(id, index),
            Announce::Song(_) | Announce::Media(_) => false,
        };
        let (mut video, mut refused) = (None, None);
        let asked = Instant::now();
        if crate::media::is_video(&item.path) {
            // Its still stands in until the video's first picture comes. On a Mac, use black
            // if the media bin has no still yet, as when macOS is waiting for permission to
            // read Documents. On other systems, the preview and the screens can ask their
            // picture loaders for a still when the bin has none.
            let still = self.bin_pictures.small(item.id).cloned().or_else(|| {
                cfg!(target_os = "macos").then(|| sp_render::Picture::from_rgba(1, 1, vec![0, 0, 0, 255])).flatten()
            });
            if let Some(still) = still {
                sp_render::show_picture(&name, still);
            }
            // Never waited for here: the player opens it on a thread of its own (see
            // `sp_video::Player::open`), and the layer shows the still until it has.
            let loops = if matches!(what, Announce::MediaPlaylist(_)) {
                !many
            } else {
                announcement_end_action(&item) == VideoEnd::Loop
            };
            match self.open_announcement_video(&item, loops) {
                Ok(player) => video = Some(player),
                Err(problem) => {
                    crate::applog::problem("announcements", &problem);
                    refused = Some(problem);
                }
            }
        } else {
            // A picture is read for the screens at once, so it goes on as soon as it can. The media bin's
            // copy stands in until then, and if it can't be read any more.
            if let Some(small) = self.bin_pictures.small(item.id) {
                sp_render::stand_in(&name, small);
            }
            sp_render::read_ahead(&slide);
        }
        let on_slide_screens = self.still_on_slide_screens(what);
        let shown = Announcement {
            slide,
            theme: media_theme(),
            video: video.as_ref().map(|player: &sp_video::Player| (name.clone(), player.frames())),
            on_slide_screens,
        };
        let title = self.media_announcement_title(what, &item.name);
        if self.announcing.as_ref().is_none_or(|was| was.what != what) {
            crate::applog::event("announcements", &format!("playing {title}"));
        }
        self.send_announcement(what, &shown, title);
        // The wait for the video's first picture, counted from when it was asked for.
        let first_picture = video.as_ref().and_then(|player| first_picture_wait(player, asked));
        self.announcing = Some(Announcing {
            what,
            at,
            item: Some(item.id),
            since: Instant::now(),
            shown,
            video,
            first_picture,
            on_slide_screens,
            lend: crate::lend_announced(),
            relend: None,
            relend_keys: None,
            relend_tries: 0,
            took_over: false,
            relend_ahead: RELEND_AHEAD,
            video_time: crate::media::VideoTime::default(),
        });
        // The one that was up is tried again at its next turn; this one's failure is kept while it is up.
        self.forget_failures_gone();
        if let Some(problem) = refused {
            self.refuse_video(OnLayer::Announcements, &item.path, problem);
        }
        self.refresh_preview(crate::PreviewChange::AtOnce);
        self.read_ahead_on_layer();
    }

    /// Opens the layer's video again once the failure to play its file has been let go of (it was asked
    /// for, read anew or changed, or FFmpeg has come), as `sync_video` does the Media layer's. How long
    /// the item has been up goes on as it was.
    pub(crate) fn sync_announcement_video(&mut self) {
        let Some(on) = self.announcing.as_ref().filter(|on| on.video.is_none()) else { return };
        let (what, at, item, since) = (on.what, on.at, on.item, on.since);
        let Some(index) = self.show.media().iter().position(|have| Some(have.id) == item) else { return };
        let path = &self.show.media()[index].path;
        if !crate::media::is_video(path) || self.failed_to_play(path) {
            return;
        }
        self.show_media_announcement(what, at, index);
        if let Some(on) = self.announcing.as_mut() {
            on.since = since;
        }
    }

    /// The scaling of a picture or video the layer may show was chosen, by a new video's shape
    /// (`App::fit_new_video`) or a person (`App::choose_media_look`), or its video took over there from
    /// another's (`App::followed_took_over`): the slide there follows. A video plays on, and its time
    /// there is as it was.
    pub(crate) fn refit_on_layer(&mut self, id: Uuid) {
        let Some(fit) = self.show.media().iter().find(|item| item.id == id).map(|item| item.fit) else { return };
        let Some(on) = self.announcing.as_mut().filter(|on| on.item == Some(id)) else { return };
        let Some(slide) = refitted(&on.shown.slide, fit) else { return };
        on.shown.slide = Arc::new(slide);
        let shown = on.shown.clone();
        if let Some(output) = self.running.as_ref().and_then(|running| running.output.as_ref()) {
            output.send(OutputMsg::Announcement(Some(shown)));
        }
        self.refresh_preview(crate::PreviewChange::AtOnce);
    }

    /// Whether what goes on round on the layer is still on the screens that show slides: a
    /// fresh start is; the same thing going on to its next slide or item keeps what it had.
    fn still_on_slide_screens(&self, what: Announce) -> bool {
        self.announcing.as_ref().filter(|on| on.what == what).is_none_or(|on| on.on_slide_screens)
    }

    /// A slide has gone on screen: the announcements go off every screen that shows slides, and
    /// stay off until started again. A lobby screen (announcements, no slides) keeps them; with
    /// none, the layer stops. Said once a run.
    pub(crate) fn announcements_off_for_slide(&mut self) {
        if !self.announcing.as_ref().is_some_and(|on| on.on_slide_screens) {
            return;
        }
        let lobby = self.running.as_ref().is_some_and(|running| lobby_screen(&running.home_state.screens));
        if lobby {
            let Some(on) = self.announcing.as_mut() else { return };
            on.on_slide_screens = false;
            on.shown.on_slide_screens = false;
            let shown = on.shown.clone();
            if let Some(running) = self.running.as_mut() {
                running.home_state.announced_in_lobby_only = true;
            }
            if let Some(output) = self.running.as_ref().and_then(|running| running.output.as_ref()) {
                output.send(OutputMsg::Announcement(Some(shown)));
            }
            crate::applog::event("announcements", "a slide went on screen: off the screens that show slides");
        } else {
            self.announcing = None;
            if let Some(running) = self.running.as_mut() {
                running.home_state.announcement_live = None;
                if let Some(output) = &running.output {
                    output.send(OutputMsg::Announcement(None));
                }
            }
            crate::applog::event("announcements", "a slide went on screen: the announcements stopped");
        }
        if !OFF_SAID.swap(true, std::sync::atomic::Ordering::Relaxed)
            && let Some(running) = self.running.as_mut()
        {
            running.home_state.notices.info(t(
                "tools.announce.off",
                "Announcements are off while a slide is on screen. Announce starts them again.",
            ));
        }
        if let Some(running) = self.running.as_ref() {
            running.home_window.request_redraw();
        }
    }

    /// What the window calls a picture or video on the layer: its name, after its media
    /// playlist's when it plays from one.
    pub(crate) fn media_announcement_title(&self, what: Announce, name: &str) -> String {
        match what {
            Announce::MediaPlaylist(id) => {
                let playlist = self.running.as_ref().and_then(|running| {
                    running.home_state.media_playlists.iter().find(|p| p.id == id).map(|p| p.name.clone())
                });
                format!("{} ({name})", playlist.unwrap_or_default())
            }
            Announce::Song(_) | Announce::Media(_) => name.to_owned(),
        }
    }

    /// Opens a video for the layer: playing, looping or not.
    fn open_announcement_video(&self, item: &MediaItem, looping: bool) -> Result<sp_video::Player, String> {
        let path = &item.path;
        let volume = self.video_volume(Place::Announcements(item.id));
        let mut player = announcement_video_player(item, looping, volume)?;
        player.play();
        crate::applog::event(
            "announcements",
            &format!(
                "playing the video {} with {}",
                crate::file_name(path),
                if player.uses_ffmpeg() { "FFmpeg" } else { "the system's player" }
            ),
        );
        Ok(player)
    }

    /// Tells the screens what the layer shows, and the window what plays there.
    fn send_announcement(&mut self, what: Announce, shown: &Announcement, title: String) {
        if let Some(running) = self.running.as_mut() {
            // Said as a step: the clock's, once the same announcement goes on by itself.
            let data = serde_json::json!({"title": title});
            if running.home_state.announcement_live.as_ref().is_some_and(|(was, _)| *was == what) {
                crate::showstate::emit_by("announcements.step", data, &crate::showstate::Who::Clock);
            } else {
                crate::showstate::emit("announcements.step", data);
                running.home_state.announced_let_go = None; // a new start, not the one let go of
            }
            if let Some(output) = &running.output {
                output.send(OutputMsg::Announcement(Some(shown.clone())));
            }
            running.home_state.announcement_live = Some((what, title));
            running.home_state.announced_last = Some(what);
            running.home_state.announced_in_lobby_only = !shown.on_slide_screens;
            running.home_window.request_redraw();
        }
    }

    /// Has the next picture of a media playlist on the layer read for the screens ahead, so it
    /// goes on at once.
    fn read_ahead_on_layer(&mut self) {
        let Some(Announce::MediaPlaylist(id)) = self.announcing.as_ref().map(|on| on.what) else { return };
        let Some((at, shown)) = self.announcing.as_ref().map(|on| (on.at, on.item)) else { return };
        let (items, all) = (self.announcement_playlist_media(id, false), self.announcement_playlist_media(id, true));
        if items.is_empty() {
            return;
        }
        let shown = shown.and_then(|item| self.show.media().iter().position(|have| have.id == item));
        let next = shown
            .map_or((at + 1) % items.len(), |shown| crate::media::Round { items: &items, all: &all, at, shown }.next());
        if shown == Some(items[next]) {
            return;
        }
        if let Some(item) = self.show.media().get(items[next])
            && !crate::media::is_video(&item.path)
        {
            sp_render::read_ahead(&media_slide(&shown_name(&item.path), &item.name, item.fit));
        }
    }

    /// The place among `items` a media playlist on the layer goes on to now from the item `shown`, up
    /// since `since`, with `next` as the first it comes to; `None` while that is still being read. Those
    /// there is nothing to show of are passed over: with no other, what is shown has another turn.
    fn next_on_layer(
        &mut self,
        playlist: Uuid,
        items: &[usize],
        next: usize,
        shown: usize,
        since: Instant,
    ) -> Option<usize> {
        for at in (0..items.len()).map(|step| (next + step) % items.len()) {
            if items[at] == shown {
                return Some(at);
            }
            match self.next_goes_up_on_layer(playlist, items[at], since) {
                Next::GoesUp => return Some(at),
                Next::Coming => return None,
                Next::PassedOver => {}
            }
        }
        None
    }

    /// Whether a media playlist on the layer goes on to this item now (as `next_goes_up` for the Media
    /// layer). A picture is waited for until it has been read, and for no longer than a video's first
    /// picture is; then its small copy goes up, or, with none, it is passed over and the operator told
    /// once. One the screens couldn't read is asked of the media bin's reader, which says whether its file
    /// has gone.
    fn next_goes_up_on_layer(&mut self, playlist: Uuid, index: usize, since: Instant) -> Next {
        let picture = |item: &&sp_model::MediaItem| !crate::media::is_video(&item.path);
        let Some(item) = self.show.media().get(index).filter(picture).cloned() else { return Next::GoesUp };
        let name = shown_name(&item.path);
        let small = self.bin_pictures.small(item.id).is_some();
        let read = match sp_render::picture_kept(&name) {
            Some(true) => true,
            None => {
                sp_render::read_ahead(&media_slide(&name, &item.name, item.fit));
                false
            }
            Some(false) => {
                let read = self.next_is_read(index) && small;
                if read {
                    sp_render::forget_unread(&name);
                }
                read
            }
        };
        let wait = &mut self.next_pictures[OnLayer::Announcements as usize];
        if read {
            wait.read(item.id);
            return Next::GoesUp;
        }
        let limit = crate::video_wait::limit();
        let waited = wait.look(item.id, since, Instant::now(), limit);
        if waited == Waited::NotYet {
            return Next::Coming;
        }
        if waited == Waited::LongEnough {
            let goes_on = if small { "its small copy goes up" } else { "it is passed over" };
            crate::applog::event(
                "announcements",
                &format!("{} hasn't been read after {limit:?}: {goes_on}", item.name),
            );
            if !small && let Some(running) = self.running.as_mut() {
                let list = running.home_state.media_playlists.iter().find(|list| list.id == playlist);
                let list = list.map_or("", |list| list.name.as_str());
                let text = crate::video_wait::not_read_skipped(&item.name, limit, false, list);
                running.home_state.notices.lasting_trouble(text);
                running.home_window.request_redraw();
            }
        }
        if small { Next::GoesUp } else { Next::PassedOver }
    }

    /// An item's file has been read anew: the screens read it again too if they couldn't before, or if it
    /// has `changed` since (a picture that was still being copied), at once where the layer or a slide that
    /// is up shows it.
    pub(crate) fn read_again_on_layer(&mut self, id: Uuid, path: &Path, changed: bool) {
        let small = self.bin_pictures.small(id).filter(|_| changed && !crate::media::is_video(path));
        let mut again = false;
        // (A slide may name it by its place in the library.)
        for name in [Some(shown_name(path)), crate::images::library_name(path)].into_iter().flatten() {
            if let Some(small) = small {
                sp_render::read_anew(&name, small);
                again = true;
            } else if sp_render::picture_kept(&name) == Some(false) {
                sp_render::forget_unread(&name);
                again = true;
            }
        }
        if again && let Some(on) = self.announcing.as_ref().filter(|on| on.item == Some(id)) {
            sp_render::read_ahead(&on.shown.slide);
            self.refresh_preview(crate::PreviewChange::AtOnce);
        }
    }

    /// Moves the Announcements layer on: a song's slide or a playlist's picture when it has been
    /// up long enough, a playlist's video when it ends; keeps a video going, and has FFmpeg take
    /// over one the system's player can't play. Says when to look again.
    pub(crate) fn tick_announcements(&mut self) -> Option<Instant> {
        let (what, at, item, since) = self.announcing.as_ref().map(|on| (on.what, on.at, on.item, on.since))?;
        match what {
            Announce::Song(song) => {
                let wait = self
                    .show
                    .presentations()
                    .get(song)
                    .and_then(|s| s.slide(at))
                    .and_then(|(_, slide)| slide.goes_on_after())
                    .unwrap_or(SECONDS);
                let due = since + wait;
                if Instant::now() < due {
                    return Some(due);
                }
                match self.next_announcement_slide(song, Some(at)) {
                    Some(next) => self.show_announcement_slide(song, next),
                    None => self.apply(vec![sp_engine::Command::Clear(sp_engine::Layer::Announcements)]),
                }
                // Looked at again straight away, to work out when the new slide is due.
                self.announcing.as_ref().map(|_| Instant::now() + Duration::from_millis(50))
            }
            Announce::Media(id) => {
                // A picture or video that has left the media bin leaves the layer, as does one
                // found missing or unreadable (put there by a macro at the start, before its file
                // was found not to be there). A video on the screens plays on from the file it has open, and
                // a picture that was read stays though its drive has gone since.
                let shown = self.layer_shows_video(OnLayer::Announcements, id);
                let there = self.running.as_ref().is_some_and(|running| {
                    let item = self.show.media().iter().find(|have| have.id == id);
                    item.is_some_and(|item| {
                        shown || self.keeps_picture(item) || running.home_state.files.unavailable(&item.path).is_none()
                    })
                });
                if !there {
                    self.apply(vec![sp_engine::Command::Clear(sp_engine::Layer::Announcements)]);
                    return None;
                }
                self.tick_announcement_video()
            }
            Announce::MediaPlaylist(id) => {
                let (items, all) =
                    (self.announcement_playlist_media(id, false), self.announcement_playlist_media(id, true));
                let index = item.and_then(|item| self.show.media().iter().position(|have| have.id == item));
                // One switched off in the playlist while it is on screen is still in it: it has
                // its time, then the playlist goes on past it.
                let off = index.is_some_and(|index| all.contains(&index) && !items.contains(&index));
                // The file on screen has left the folder the playlist follows: what goes on next,
                // and when, is worked out with the folder's files (`tick_followed`), which holds
                // the last picture rather than clearing while a new file may be on its way.
                if index.is_some_and(|index| !items.contains(&index)) && !off && self.follows_folder(id) {
                    let soon = Instant::now() + Duration::from_millis(250);
                    return Some(self.tick_announcement_video().map_or(soon, |at| at.min(soon)));
                }
                // Nothing left in it to play clears the layer; but the item shown, switched off
                // while it is up (or clicked while every item is off), stays, as the last item
                // that is on does: with nothing to go on to, it is never done.
                if items.is_empty() && !off {
                    self.apply(vec![sp_engine::Command::Clear(sp_engine::Layer::Announcements)]);
                    return None;
                }
                let is_video = index
                    .and_then(|index| self.show.media().get(index))
                    .is_some_and(|i| crate::media::is_video(&i.path));
                let ended = self.announcing.as_ref().and_then(|on| on.video.as_ref()).is_some_and(|v| v.ended());
                let round = index.map(|shown| crate::media::Round { items: &items, all: &all, at, shown });
                let seconds =
                    index.map_or(crate::media::PICTURE_SECONDS, |index| self.playlist_picture_seconds(id, index));
                // A video with a time of its own in the playlist gives way after it, or at its
                // end if that comes first; without one it plays to its end.
                let video_seconds = index.filter(|_| is_video).and_then(|index| self.playlist_video_seconds(id, index));
                // Its time counts while it is seen playing: from its first picture on the
                // screens, not while paused or waiting for the sound's output, and only with
                // another item to go on to.
                let has_others = round.is_some_and(|round| round.others());
                let played = self.announcing.as_mut().map_or(Duration::ZERO, |on| {
                    let plays = on.video.as_ref().is_some_and(|video| {
                        video.ready() && video.playing() && !video.waiting_for_output() && video.problem().is_none()
                    });
                    on.video_time.look(Instant::now(), is_video && plays && has_others)
                });
                let timed = crate::media::video_timed(played, video_seconds);
                // One that won't play is gone on from once it has been up as long as a picture, and the
                // playlist's files are looked at meanwhile: one put right is tried again.
                let layer = OnLayer::Announcements;
                let wont_play = is_video && item.is_some_and(|item| self.video_wont_play(layer, item));
                // (All that are on in it, one that failed elsewhere too.)
                let files = || {
                    let playlists = self.running.as_ref().map(|running| &running.home_state.media_playlists);
                    let playlist = playlists.and_then(|playlists| playlists.iter().find(|p| p.id == id));
                    playlist.map(|playlist| playlist.files_on().cloned().collect::<Vec<_>>()).unwrap_or_default()
                };
                let looked = wont_play.then(|| self.rounds_failed[layer as usize].look(files));
                let (look_due, changed) = looked.unzip();
                if self.failed_files_changed(&changed.unwrap_or_default()) {
                    return Some(Instant::now() + Duration::from_millis(50));
                }
                let dwell = Duration::from_secs(u64::from(crate::media::PICTURE_SECONDS));
                let dwelt = since.elapsed() >= dwell;
                // The item shown has gone from the playlist, or has had its time: the next one.
                let done = match round {
                    // Taken out of the playlist (or gone missing) while it is up: at once.
                    Some(round) if !round.listed() => true,
                    Some(round) if is_video => crate::media::video_done(round.others(), ended, timed, wont_play, dwelt),
                    Some(round) => round.picture_done(since.elapsed(), seconds),
                    None => true,
                };
                // After the one shown, wherever it is now (the playlist may have been reordered while
                // it played); if it was switched off, the next that is on; if it was taken out, the
                // one in its place. The one shown stays up until the next picture has been read.
                let mut next_at = round.map_or(at, |round| round.next());
                if let Some(round) = round.filter(|_| done && !items.is_empty()) {
                    let Some(next) = self.next_on_layer(id, &items, next_at, round.shown, since) else {
                        let soon = Instant::now() + Duration::from_millis(250);
                        return Some(self.tick_announcement_video().map_or(soon, |at| at.min(soon)));
                    };
                    next_at = next;
                }
                // A whole round of videos that wouldn't play: it stays on the last of them, and says so.
                let counts = wont_play && round.is_some_and(|round| round.counts_toward_round());
                let after = done.then(|| self.rounds_failed[layer as usize].done(counts, items.len()));
                if after == Some(AfterItem::Stops) {
                    self.say_none_would_play("announcements", id);
                }
                if after == Some(AfterItem::GoesOn) {
                    let next_at = next_at % items.len();
                    self.show_media_announcement(what, next_at, items[next_at]);
                    return Some(Instant::now() + Duration::from_millis(50));
                }
                // A video loops while nothing else in the playlist is on, and plays to its end
                // once something is (an item switched on again while it loops).
                if is_video {
                    self.loop_as_playlist_asks(layer);
                }
                let video_due = self.tick_announcement_video();
                let others = round.is_some_and(|round| round.others());
                let picture_due = (!is_video && others).then(|| since + Duration::from_secs(u64::from(seconds)));
                // A video with a time of its own is looked at often enough to count it.
                let timed_due = video_seconds.filter(|_| others).map(|_| Instant::now() + Duration::from_millis(200));
                // One with no player is gone on from in its time, unless the playlist has stopped on it.
                let no_player = self.announcing.as_ref().is_some_and(|on| on.video.is_none());
                let waits = is_video && others && no_player && !self.rounds_failed[layer as usize].has_stopped();
                let failed_due = waits.then(|| since + dwell);
                [video_due, picture_due, timed_due, failed_due, look_due].into_iter().flatten().min()
            }
        }
    }

    /// Keeps the video on the layer going, if one plays: FFmpeg takes over a video the system's
    /// player can't play. Says when to look at it again.
    fn tick_announcement_video(&mut self) -> Option<Instant> {
        let on = self.announcing.as_mut()?;
        let what = on.what;
        let player = on.video.as_mut()?;
        let wait = player.tick();
        // What happens at the end is done once, as it comes: one chosen after is for the next.
        // Here only CLEAR does anything: NEXT stops, as STOP does, so the show behind the layer
        // isn't moved by it (see `then`).
        if player.take_ended()
            && let Announce::Media(id) = what
            && let Some(item) = self.show.media().iter().find(|item| item.id == id)
            && announcement_end_action(item) == VideoEnd::Clear
        {
            self.video_finished(sp_engine::Layer::Announcements, VideoEnd::Clear, id);
            return self.announcing.is_some().then(Instant::now);
        }
        if let Some(note) = player.take_note() {
            crate::applog::event("announcements", &note);
        }
        let behind = player.take_behind().map(|how| (player.path().to_owned(), how, player.easier_copy()));
        if player.take_kept_up() {
            self.media_check.played(player.path(), false);
        }
        let handed = player.take_handed_over();
        let problem = player.problem().map(crate::media::player_problem);
        if let Some((path, how, easier)) = behind {
            self.say_video_behind(&path, how, easier);
        }
        match handed {
            Some(Ok(path)) => {
                crate::applog::event(
                    "announcements",
                    &format!("{} took over at the end of the pass", crate::file_name(&path)),
                );
                let item = self.announcing.as_ref().and_then(|on| on.item);
                let item = item.and_then(|id| self.show.media().iter().find(|i| i.id == id));
                if item.is_some_and(|item| item.path != path) {
                    // Another item, from a followed folder: it is the one on screen now.
                    self.followed_took_over(OnLayer::Announcements, &path);
                } else if let Some(name) = item.map(|i| i.name.clone()) {
                    // The window names the new file (its media bin item has its name now).
                    let title = self.media_announcement_title(what, &name);
                    if let Some(running) = self.running.as_mut() {
                        running.home_state.announcement_live = Some((what, title));
                        running.home_window.request_redraw();
                    }
                }
            }
            Some(Err(problem)) => {
                crate::applog::problem("announcements", &format!("the new file couldn't take over: {problem}"))
            }
            None => {}
        }
        let Some(problem) = problem else {
            let first_picture = self.look_at_announcement_first_picture();
            let relend = self.tick_announcement_relend();
            return [Some(Instant::now() + wait), first_picture, relend].into_iter().flatten().min();
        };
        let on = self.announcing.as_mut()?;
        let player = on.video.as_mut()?;
        crate::applog::problem("announcements", &problem);
        let path = player.path().to_owned();
        // The screens go on taking its pictures, FFmpeg's now.
        let goes_on = if player.uses_ffmpeg() { Err(problem) } else { player.go_on_with_ffmpeg() };
        match goes_on {
            Ok(()) => {
                crate::applog::event(
                    "announcements",
                    &format!("playing the video {} with FFmpeg instead", crate::file_name(player.path())),
                );
                // Its first picture is waited for anew, and a second copy of the player before is let go.
                on.first_picture = first_picture_wait(player, Instant::now());
                (on.relend, on.took_over) = (None, false);
                Some(Instant::now() + Duration::from_millis(100))
            }
            Err(problem) => {
                on.video = None;
                // What was said of it not having started is over (`show_announcement_in_window`).
                on.first_picture = None;
                self.refuse_video(OnLayer::Announcements, &path, problem);
                // Its playlist goes on from it, or has its files looked at, from the next look.
                Some(Instant::now() + Duration::from_millis(50))
            }
        }
    }

    /// Files of the layer's playlist have changed: those that had failed to play are tried again, at
    /// once where one is up. True when there were any.
    fn failed_files_changed(&mut self, changed: &[std::path::PathBuf]) -> bool {
        let mut any = false;
        for path in changed {
            any |= self.let_failure_go(path);
        }
        if any {
            self.refresh_output();
        }
        any
    }

    /// Opens the layer's video again when the screens would now take its pictures another way
    /// than it lends them, and has the new copy take over without a stop. On a display's planes
    /// a video alone on the layer is decoded into the display's memory and shown on the video
    /// plane; with a screen that goes out over NDI or SDI it is asked as pixels and painted
    /// (`crate::lend_announced`). When such an output is added or taken away while the video
    /// plays, the pictures are in the wrong place for what the screens then do: painting every
    /// picture for the output out of the display's memory held the screens' thread 1.2 s at
    /// the change and over 0.1 s 38 times after, on a Raspberry Pi 4.
    ///
    /// The second copy is opened silent and paused at a place [`RELEND_AHEAD`] ahead. When its
    /// picture is there and the playing copy reaches that place, it plays on from there with
    /// the playing one's sound level, the screens are told its pictures, and the first copy is
    /// closed: one video's sound is heard at any time, and the layer's own times (how long the
    /// item has been up, the video's own time in a media playlist) go on as they were. Says
    /// when to look again.
    fn tick_announcement_relend(&mut self) -> Option<Instant> {
        let again = self.step_announcement_relend();
        // (While a copy is open or about to be: an output that began meanwhile waits for it.)
        let relending = |on: &Announcing| on.relend.is_some() || on.relend_keys.is_some();
        crate::say_relending(self.announcing.as_ref().is_some_and(relending));
        again
    }

    fn step_announcement_relend(&mut self) -> Option<Instant> {
        let wanted = crate::lend_announced();
        let seen = crate::announced_seen();
        let item = self.announcing.as_ref().and_then(|on| on.item)?;
        let volume = self.video_volume(Place::Announcements(item));
        let now = Instant::now();
        let on = self.announcing.as_mut()?;
        let player = on.video.as_mut()?;
        let playing = player.playing() && player.ready() && player.next_file().is_none() && !player.ended();
        let position = player.position();
        // (One that took over part way plays to its end once: a copy at its start takes over
        // there, lending as it does.)
        let round = on.took_over && player.restarts_at_end();
        // (Lent as the screens take them, nothing is owed: the next output that comes or goes
        // has its own tries. Counted on, three copies let go as outputs went again left every
        // later output with each picture copied out for as long as the video played.)
        if wanted == on.lend && !round {
            on.relend_tries = 0;
        }
        let other_wanted = (wanted != on.lend || round) && seen;
        let mut sought = false;
        if let Some(relend) = on.relend.as_mut() {
            relend.player.tick();
            let (before, looked) = relend.seen;
            if relend_place_jumped(before, position, now.duration_since(looked).as_secs_f64()) {
                // (Round its end, for a copy that waits at the start for that; anything else
                // is a seek, and the copy waits at the wrong place.)
                let round = relend.across.is_some() && position < before && position - relend.at < 1.0;
                (relend.gone_round, sought) = (relend.gone_round || round, !round);
            }
            relend.seen = (position, now);
        }
        let soon = Some(now + Duration::from_millis(50));
        let mut step = relend_step(RelendRoad {
            other_wanted: other_wanted && !sought,
            playing,
            tries: on.relend_tries,
            copy: on.relend.as_ref().map(|relend| {
                let across = relend.across.map(|end| (end, relend.gone_round));
                let open = now.duration_since(relend.opened).as_secs_f64();
                (relend.lend == wanted, relend.player.ready(), relend_due_in(relend.at, position, across), open)
            }),
        });
        if matches!(step, RelendStep::LetGo | RelendStep::Late) {
            let took = on.relend.take().map_or(0.0, |relend| now.duration_since(relend.opened).as_secs_f64());
            let words = if sought {
                "the playing one was sought meanwhile".to_owned()
            } else if step == RelendStep::Late {
                on.relend_ahead = relend_ahead_after(took);
                format!(
                    "its picture was not there when the playing one passed its place, {took:.1} s after it was \
                     opened; the next waits {:.1} s ahead",
                    on.relend_ahead
                )
            } else {
                "the screens take the pictures as the playing one lends them, or it does not play".to_owned()
            };
            crate::applog::event("announcements", &format!("the video opened a second time was closed: {words}"));
            // (The next is opened at once: an output that waits for it goes on waiting.)
            let road = RelendRoad { other_wanted, playing, tries: on.relend_tries, copy: None };
            step = relend_step(road);
        }
        if step != RelendStep::Open {
            on.relend_keys = None;
        }
        match step {
            RelendStep::Nothing | RelendStep::LetGo | RelendStep::Late => None,
            RelendStep::Wait => {
                let due = on.relend.as_ref().map(|relend| relend.due)?;
                Some(due.max(now + Duration::from_millis(5)).min(now + Duration::from_millis(50)))
            }
            RelendStep::Open => {
                let item = on.item.and_then(|id| self.show.media().iter().find(|item| item.id == id))?;
                let range = crate::video_range(item.video);
                let (start, end) = range.bounds(player.duration());
                let least = on.relend_ahead;
                // Only for its going round: opened at its start a few seconds before its end.
                let for_round = wanted == on.lend;
                let left = end.map(|end| end - position);
                if for_round && left.is_none_or(|left| left > RELEND_ROUND_LEAD) {
                    on.relend_keys = None;
                    let wait = left.map_or(1.0, |left| (left - RELEND_ROUND_LEAD).clamp(0.05, 1.0));
                    return Some(now + Duration::from_secs_f64(wait));
                }
                // (At a key picture when one comes soon enough: where they are is asked first,
                // and the copy is opened when that is known.)
                let keys = if for_round {
                    Vec::new()
                } else {
                    let asked = match on.relend_keys.take() {
                        Some(asked) => asked,
                        None => {
                            on.relend_keys = RelendKeys::ask(&item.path, position + least);
                            if on.relend_keys.is_some() {
                                return soon;
                            }
                            RelendKeys { since: now, said: std::sync::mpsc::channel().1 }
                        }
                    };
                    let Some(keys) = asked.answer() else {
                        on.relend_keys = Some(asked);
                        return soon;
                    };
                    keys
                };
                let at_key = relend_at_key(&keys, position, least, end).map(|key| (key, key - position, false));
                let elsewhere = || {
                    let ahead = if for_round { RELEND_ROUND_LEAD + RELEND_LATE } else { on.relend_ahead };
                    relend_at(position, ahead, start, end, player.looping())
                };
                let Some((at, ahead, across)) = at_key.or_else(elsewhere).filter(|(.., across)| *across || !for_round)
                else {
                    // (It ends before a copy could take over: it plays out as it is.)
                    on.relend_tries = RELEND_TRIES;
                    return None;
                };
                // (With the item's own points, and sought to its place before it starts: one
                // opened with other points is started again when it is given these.)
                let begin = sp_video::Begin { looping: player.looping(), range };
                on.relend_tries += 1;
                match video_sound::open_beside(player, &item.path, wanted, begin) {
                    Ok(mut copy) => {
                        // (It goes round at its end by itself, where FFmpeg plays it.)
                        copy.join_start();
                        copy.seek(at);
                        let due = now + Duration::from_secs_f64(ahead);
                        let across = across.then_some(end).flatten();
                        on.relend = Some(Relend {
                            player: copy,
                            lend: wanted,
                            at,
                            due,
                            opened: now,
                            across,
                            seen: (position, now),
                            gone_round: false,
                        });
                        let why = if for_round {
                            "the video took over part way in and reaches its end"
                        } else {
                            "the screens take the video's pictures another way now"
                        };
                        let place = match (at_key.is_some(), across.is_some()) {
                            (true, _) => "a key picture",
                            (_, true) => "its start, for when the playing one reaches its end",
                            _ => "between key pictures",
                        };
                        crate::applog::event(
                            "announcements",
                            &format!(
                                "{why}: {} is opened a second time at {at:.2} s, {ahead:.1} s ahead ({place}), to \
                                 take over there",
                                crate::file_name(&item.path),
                            ),
                        );
                        soon
                    }
                    Err(problem) => {
                        crate::applog::problem(
                            "announcements",
                            &format!("the video could not be opened a second time: {problem}"),
                        );
                        None
                    }
                }
            }
            RelendStep::Swap => {
                let Relend { player: mut copy, lend, at, opened, across, .. } = on.relend.take()?;
                copy.set_volume(volume);
                copy.play();
                if let Some((_, frames)) = on.shown.video.as_mut() {
                    *frames = copy.frames();
                }
                // (The copy that played is closed here, and its sound with it.)
                on.video = Some(copy);
                (on.lend, on.relend_tries, on.relend_ahead) = (lend, 0, RELEND_AHEAD);
                // (From its start FFmpeg takes it round by itself.)
                on.took_over = across.is_none();
                crate::applog::event(
                    "announcements",
                    &format!(
                        "the video opened a second time took over at {at:.2} s, {:.1} s after it was opened; the one \
                         before was at {position:.2} s",
                        now.duration_since(opened).as_secs_f64()
                    ),
                );
                let shown = on.shown.clone();
                if let Some(output) = self.running.as_ref().and_then(|running| running.output.as_ref()) {
                    output.send(OutputMsg::Announcement(Some(shown)));
                }
                soon
            }
        }
    }

    /// Looks again whether the video on the layer has given its first picture (see
    /// `video_wait`). Nothing waits for it meanwhile: the layer shows its still. Past the limit
    /// with none, the log says so and the operator is told once, naming the file; the video
    /// goes on opening (a slow computer's FFmpeg has taken 15 s and more), and a picture that
    /// comes after takes the notice back. A media playlist goes on from it instead, and the
    /// operator is told that, as on the Media layer. Says when to look again.
    fn look_at_announcement_first_picture(&mut self) -> Option<Instant> {
        use crate::video_wait::Change;
        let goes_on = self.playlist_goes_on_from_video(OnLayer::Announcements, false);
        let on = self.announcing.as_mut()?;
        let (what, item) = (on.what, on.item);
        let player = on.video.as_ref()?;
        let wait = on.first_picture.as_mut()?;
        let now = Instant::now();
        let change = wait.look(player.ready(), now);
        let name = crate::file_name(player.path());
        let (waited_for, limit) = (wait.waited(now), wait.limit());
        let waited = format!("{:.1} s", waited_for.as_secs_f64());
        if let Some(item) = item.filter(|_| matches!(change, Change::Came | Change::CameLate)) {
            let playlist = if let Announce::MediaPlaylist(playlist) = what { Some(playlist) } else { None };
            self.video_starts_after_all("announcements", item, playlist, &name);
        }
        let wait = self.announcing.as_mut()?.first_picture.as_mut()?;
        match change {
            Change::GaveUp if goes_on => {
                if let (Announce::MediaPlaylist(playlist), Some(item)) = (what, item) {
                    self.say_video_skipped("announcements", playlist, item, &name, (waited_for, limit));
                }
            }
            Change::GaveUp => {
                crate::applog::event(
                    "announcements",
                    &format!(
                        "no picture of {name} came in {waited}, the most a video's first picture is waited for: the \
                         layer goes on showing its still, and its pictures go on screen if they come"
                    ),
                );
                let text = crate::video_wait::not_started(&name, limit);
                wait.notice = Some(text.clone());
                self.announcement_not_started = Some(text.clone());
                if let Some(running) = self.running.as_mut() {
                    running.home_state.notices.trouble(text);
                }
            }
            Change::CameLate => {
                crate::applog::event(
                    "announcements",
                    &format!("the first picture of {name} came {waited} after it was asked for, after the limit"),
                );
                if let Some(text) = wait.notice.take() {
                    self.announcement_not_started = None;
                    if let Some(running) = self.running.as_mut() {
                        running.home_state.notices.withdraw(&text);
                    }
                }
            }
            Change::Came | Change::Nothing => {}
        }
        self.announcing.as_ref()?.first_picture.as_ref()?.due(now)
    }

    /// Tells the window which picture or video the layer shows and how its video plays. Run on
    /// every pass of the event loop, so the window follows the layer however it changed (cleared,
    /// taken off by a slide, on to a media playlist's next item, FFmpeg taking over a video); it
    /// is drawn again only when what it shows changes (the time left, by whole seconds).
    pub(crate) fn show_announcement_in_window(&mut self) {
        // What was said of a video on the layer that hadn't started is taken back once it is no
        // longer true: the layer has gone on to something else (another item, Clear, a slide).
        if let Some(text) = self.announcement_not_started.as_ref() {
            let said_of = self.announcing.as_ref().and_then(|on| on.first_picture.as_ref()?.notice.as_ref());
            if said_of != Some(text) {
                crate::applog::event(
                    "announcements",
                    "the video the notice said hadn't started is no longer on the layer: the notice is taken back",
                );
                if let (Some(text), Some(running)) = (self.announcement_not_started.take(), self.running.as_mut()) {
                    running.home_state.notices.withdraw(&text);
                }
            }
        }
        let Some(running) = self.running.as_mut() else { return };
        let was = running.home_state.announcement_media.take();
        let now = self.announcing.as_ref().and_then(|on| {
            let item = on.item?;
            let video = on.video.as_ref().map(|player| {
                // The player doesn't say whether it is muted: the window remembers, for the same
                // video.
                let muted = was.as_ref().filter(|was| was.item == item).and_then(|was| was.video.as_ref());
                let media = self.show.media().iter().find(|have| have.id == item);
                crate::home::VideoLive {
                    name: media.map(|have| have.name.clone()).unwrap_or_default(),
                    position: player.position(),
                    duration: player.duration(),
                    playing: player.playing(),
                    looping: player.looping(),
                    sound: player.has_sound(),
                    muted: muted.is_some_and(|video| video.muted),
                    end_action: media.map_or(VideoEnd::Loop, announcement_end_action),
                    in_playlist: matches!(on.what, Announce::MediaPlaylist(_)),
                    settings: media.map_or_else(Default::default, |have| have.video),
                    start_past: player.start_past(),
                }
            });
            Some(Shown { item, video, over_slides: on.on_slide_screens })
        });
        let sound = |shown: &Option<Shown>| {
            shown
                .as_ref()
                .and_then(|shown| shown.video.as_ref().map(|video| (shown.item, shown.over_slides, video.muted)))
        };
        if sound(&was) != sound(&now) {
            crate::redraw_video_sound(running);
        }
        // Only the Program preview's readout shows the position, in whole seconds.
        let shows_position = running.home_state.preview_words_painted && !running.home_occluded;
        let drawn = |shown: &Option<Shown>| {
            shown.clone().map(|mut shown| {
                if let Some(video) = shown.video.as_mut() {
                    video.position = if shows_position { video.position.floor() } else { 0.0 };
                }
                shown
            })
        };
        // Its slide too, for the timers it shows (`studio::timers_on_screen`).
        let slide = self.announcing.as_ref().map(|on| (on.shown.slide.clone(), on.shown.on_slide_screens));
        let same = match (&running.home_state.announcement_slide, &slide) {
            (Some((was, over)), Some((now, now_over))) => std::sync::Arc::ptr_eq(was, now) && over == now_over,
            (was, now) => was.is_none() && now.is_none(),
        };
        if drawn(&was) != drawn(&now) || !same {
            running.home_window.request_redraw();
        }
        running.home_state.announcement_media = now;
        running.home_state.announcement_slide = slide;
    }

    /// Carries out what the operator asked of the video on the layer, from the keys under the
    /// preview.
    pub(crate) fn handle_announcement_video(&mut self) {
        let quiet = self.quiet();
        let Some(running) = self.running.as_mut() else { return };
        let Some(request) = running.home_state.announcement_video_request.take() else { return };
        let Some(on) = self.announcing.as_mut() else { return };
        let Some(id) = on.item else { return };
        let shown = running
            .home_state
            .announcement_media
            .as_mut()
            .filter(|shown| shown.item == id)
            .and_then(|shown| shown.video.as_mut());
        let (Some(player), Some(shown)) = (on.video.as_mut(), shown) else { return };
        let settings = crate::ask_of_video(player, shown, request);
        if matches!(request, crate::home::VideoRequest::Muted(_)) {
            player.set_volume(video_sound::volume(Some(&running.home_state), quiet, Place::Announcements(id)));
        }
        running.home_window.request_redraw();
        crate::redraw_video_sound(running);
        // Started over in a media playlist going round: the time it has of its own starts again.
        if request == crate::home::VideoRequest::Restart {
            on.video_time.start_over();
        }
        if let Some(settings) = settings {
            self.keep_video_settings(id, settings);
        }
        self.remote.stir();
    }

    pub(crate) fn sync_announcement_video_settings(&mut self) {
        let quiet = self.quiet();
        let has_others = self.announcement_has_others();
        let Some(on) = self.announcing.as_mut() else { return };
        let Some(item) = on.item.and_then(|id| self.show.media().iter().find(|item| item.id == id)) else { return };
        let Some(player) = on.video.as_mut() else { return };
        let state = self.running.as_ref().map(|running| &running.home_state);
        let volume = video_sound::volume(state, quiet, Place::Announcements(item.id));
        let loops = if matches!(on.what, Announce::MediaPlaylist(_)) {
            !has_others
        } else {
            announcement_end_action(item) == VideoEnd::Loop
        };
        player.set_looping(loops);
        player.set_playback_range(crate::video_range(item.video));
        player.set_volume(volume);
    }

    /// The video of a media bin item playing on the layer has a new file: it is opened now and
    /// takes over at the end of the pass under way (see `play_new_file_next`). Nothing for an
    /// item not playing there, or one of several in a media playlist going round (the playlist
    /// opens the new file next time round).
    pub(crate) fn play_next_on_layer(&mut self, id: Uuid, path: &std::path::Path) -> Result<(), String> {
        let one_of_many = matches!(self.announcing.as_ref().map(|on| on.what), Some(Announce::MediaPlaylist(_)))
            && self.announcement_has_others();
        let Some(on) = self.announcing.as_mut().filter(|on| on.item == Some(id)) else { return Ok(()) };
        let Some(player) = on.video.as_mut().filter(|_| !one_of_many) else { return Ok(()) };
        player.play_next(path)?;
        crate::applog::event("announcements", &format!("{} takes over at the end of the pass", crate::file_name(path)));
        Ok(())
    }

    /// Whether the media playlist on the layer has an item that is on other than the one shown:
    /// something to go on to (never for anything else on the layer).
    pub(crate) fn announcement_has_others(&self) -> bool {
        let Some((Announce::MediaPlaylist(id), item)) = self.announcing.as_ref().map(|on| (on.what, on.item)) else {
            return false;
        };
        match item.and_then(|item| self.show.media().iter().position(|have| have.id == item)) {
            Some(shown) => self.announcement_playlist_has_others(id, shown),
            None => self.announcement_playlist_media(id, false).len() > 1,
        }
    }

    /// The media bin items on the Announcements layer, or that will be: the picture or video
    /// itself, or every item of the media playlist (so a followed folder doesn't take one out
    /// of the bin from under it).
    pub(crate) fn announced_media(&self) -> Vec<Uuid> {
        let Some(on) = self.announcing.as_ref() else { return Vec::new() };
        let mut items: Vec<Uuid> = on.item.into_iter().collect();
        if let Announce::MediaPlaylist(id) = on.what {
            items.extend(
                self.announcement_playlist_media(id, false)
                    .into_iter()
                    .filter_map(|at| self.show.media().get(at).map(|i| i.id)),
            );
        }
        items
    }

    /// What the Announcements layer plays, in words, for `sp status`: the song and its slide
    /// (from 1), the picture or video, or the media playlist and the item it is on.
    pub(crate) fn announcing_words(&self) -> Option<String> {
        let on = self.announcing.as_ref()?;
        match on.what {
            Announce::Song(song) => {
                let song = self.show.presentations().get(song)?;
                Some(format!("{}, slide {}", song.title, on.at + 1))
            }
            Announce::Media(_) | Announce::MediaPlaylist(_) => self
                .running
                .as_ref()
                .and_then(|running| running.home_state.announcement_live.as_ref())
                .map(|(_, title)| title.clone()),
        }
        .map(|words| {
            if on.on_slide_screens { words } else { format!("{words} (lobby screens only: a slide went on screen)") }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_opened_again_waits_ahead_of_the_playing_one_and_round_the_end_of_one_that_loops() {
        assert_eq!(relend_at(3.0, 2.0, 0.0, Some(60.0), true), Some((5.0, 2.0, false)));
        assert_eq!(relend_at(3.0, 4.5, 0.0, None, false), Some((7.5, 4.5, false)));
        // Near the end of a video that loops: where the playing one will be after going round,
        // also between its own points.
        // (At its start, to take over as the playing one reaches its end: never some way in.)
        assert_eq!(relend_at(59.5, 2.0, 0.0, Some(60.0), true), Some((0.0, 0.5, true)));
        assert_eq!(relend_at(29.0, 2.0, 10.0, Some(30.0), true), Some((10.0, 1.0, true)));
        assert_eq!(relend_at(20.0, 2.0, 0.0, Some(20.0), true), Some((0.0, 0.0, true)));
        // One that does not loop plays out as it is.
        assert_eq!(relend_at(59.5, 2.0, 0.0, Some(60.0), false), None);
        assert_eq!(relend_at(57.9, 2.0, 0.0, Some(60.0), false), None);
        assert_eq!(relend_at(50.0, 2.0, 0.0, Some(60.0), false), Some((52.0, 2.0, false)));
    }

    #[test]
    fn the_next_copy_waits_further_ahead_than_the_last_ones_picture_took() {
        // The key picture it waits at: the first far enough ahead, before the end.
        let keys = [5.05, 7.03, 9.02, 11.0];
        assert_eq!(relend_at_key(&keys, 4.5, 1.0, Some(20.0)), Some(7.03));
        assert_eq!(relend_at_key(&keys, 4.0, 1.0, Some(20.0)), Some(5.05));
        assert_eq!(relend_at_key(&keys, 4.0, 4.5, None), Some(9.02));
        assert_eq!(relend_at_key(&keys, 9.5, 1.0, Some(11.1)), None, "too near its end");
        assert_eq!(relend_at_key(&keys, 10.5, 1.0, Some(20.0)), None);
        assert_eq!(relend_at_key(&[], 4.0, 1.0, None), None);
        // Never told to FFmpeg as a time before the key picture's own.
        assert_eq!(relend_at_key(&[7.033333], 4.0, 1.0, None), Some(7.034));
        assert_eq!(relend_at_key(&[9.016667], 4.0, 1.0, None), Some(9.017));
        assert_eq!(relend_ahead_after(0.4), RELEND_AHEAD);
        assert_eq!(relend_ahead_after(3.0), 4.5);
        assert_eq!(relend_ahead_after(60.0), RELEND_AHEAD_MOST);
        // The playing video's own place says when it is there; the clock does for one that
        // goes round its end on the way, whose place is far from the copy's until then.
        assert_eq!(relend_due_in(12.0, 10.5, None), 1.5);
        assert_eq!(relend_due_in(12.0, 12.25, None), -0.25);
        // A stalled video is waited for where it is, however long the copy has been open.
        assert_eq!(relend_due_in(12.0, 9.0, None), 3.0);
        // A copy at the start waits for the playing one's end: due when it stands there (it
        // is not taken over 2 s on by the clock, at some place past the start), and past by
        // as far as the playing one is in again once it has gone round by itself.
        assert_eq!(relend_due_in(0.0, 19.5, Some((20.0, false))), 0.5);
        assert_eq!(relend_due_in(0.0, 20.0, Some((20.0, false))), 0.0);
        assert_eq!(relend_due_in(0.0, 20.02, Some((20.0, false))), 0.0);
        assert_eq!(relend_due_in(0.0, 0.1, Some((20.0, true))), -0.1);
        assert_eq!(relend_due_in(10.0, 10.5, Some((30.0, true))), -0.5);
        // Playing on moves the place a little forward between two looks; a seek or the end
        // moves it back or far on.
        assert!(!relend_place_jumped(4.0, 4.05, 0.05));
        assert!(!relend_place_jumped(4.0, 4.0, 0.05));
        assert!(!relend_place_jumped(4.0, 3.9, 0.05));
        assert!(!relend_place_jumped(4.0, 6.4, 1.5), "the app looked late");
        assert!(relend_place_jumped(19.98, 0.03, 0.05));
        assert!(relend_place_jumped(4.0, 12.0, 0.05));
        assert!(relend_place_jumped(4.0, 3.5, 0.05));
    }

    #[test]
    fn a_video_opened_again_takes_over_only_with_its_picture_at_the_playing_ones_place() {
        let road = RelendRoad { other_wanted: true, playing: true, tries: 0, copy: None };
        assert_eq!(relend_step(road), RelendStep::Open);
        // Nothing to change (or no screen shows the layer); a video that is paused, has ended
        // or has given no picture yet; or one that was tried often enough.
        assert_eq!(relend_step(RelendRoad { other_wanted: false, ..road }), RelendStep::Nothing);
        assert_eq!(relend_step(RelendRoad { playing: false, ..road }), RelendStep::Nothing);
        assert_eq!(relend_step(RelendRoad { tries: RELEND_TRIES, ..road }), RelendStep::Nothing);
        let with = |wanted, ready, due_in: f64| RelendRoad {
            copy: Some((wanted, ready, due_in, 2.0 - due_in)),
            tries: 1,
            ..road
        };
        // Its picture has not come, or the playing one is not there yet: it waits, silent.
        assert_eq!(relend_step(with(true, false, 1.2)), RelendStep::Wait);
        assert_eq!(relend_step(with(true, true, 0.4)), RelendStep::Wait);
        // There, with its picture: it takes over, up to a quarter of a second after.
        assert_eq!(relend_step(with(true, true, 0.0)), RelendStep::Swap);
        assert_eq!(relend_step(with(true, true, -0.2)), RelendStep::Swap);
        // Its picture comes too late, or is not there in time: closed, not shown from a place
        // long past, and not waited for any longer.
        assert_eq!(relend_step(with(true, true, -0.3)), RelendStep::Late);
        assert_eq!(relend_step(with(true, false, -0.2)), RelendStep::Wait);
        assert_eq!(relend_step(with(true, false, -0.3)), RelendStep::Late);
        assert_eq!(relend_step(with(true, false, -9.0)), RelendStep::Late);
        // The screens changed back meanwhile, or again; or the video was paused: closed.
        assert_eq!(relend_step(RelendRoad { other_wanted: false, ..with(true, true, 0.0) }), RelendStep::LetGo);
        assert_eq!(relend_step(with(false, true, 0.0)), RelendStep::LetGo);
        assert_eq!(relend_step(RelendRoad { playing: false, ..with(true, true, 0.5) }), RelendStep::LetGo);
    }

    #[test]
    fn a_clear_takes_the_layer_off_whenever_the_screens_hold_it() {
        use sp_engine::{Command, Layer};
        let live = || Some((Announce::Song(0), "Notices".to_owned()));
        for clear in [Command::ClearAll, Command::Clear(Layer::Announcements)] {
            assert!(clear_layer(&mut Some(()), &mut live(), true, &clear));
            // Held by the screens, or named in the window, with nothing known to play there.
            assert!(clear_layer(&mut None::<()>, &mut None, true, &clear));
            let mut named = live();
            assert!(clear_layer(&mut None::<()>, &mut named, false, &clear));
            assert_eq!(named, None);
            assert!(!clear_layer(&mut None::<()>, &mut None, false, &clear), "nothing there");
        }
        let (mut playing, mut named) = (Some(()), live());
        for other in [Command::Clear(Layer::Slides), Command::Clear(Layer::Media), Command::Next] {
            assert!(!clear_layer(&mut playing, &mut named, true, &other));
        }
        assert!(playing.is_some() && named.is_some(), "any other command leaves it on");
    }

    #[test]
    fn announcement_video_lends_planes_and_keeps_alpha_rows() {
        crate::tests::assert_box_video_formats("announcements", |path| {
            let item = MediaItem::new("Notices".to_owned(), path.to_owned());
            announcement_video_player(&item, true, 0.0)
        });
    }

    /// A song's slide that is only media (a video dragged into the song) is drawn with Blank
    /// where its media is shown, but the layer shows the slide without it: there it stays the
    /// empty slide of its theme it always was, with the theme's layout for words, whose
    /// background covers what is under the layer. Any other slide is shown as it is.
    #[test]
    fn a_songs_slide_that_is_only_media_stays_an_empty_slide_of_its_theme_on_the_layer() {
        let theme = Theme::builtin();
        let video =
            Slide { actions: vec![sp_model::ShowAction::Media { id: Uuid::new_v4() }], ..Slide::new(Vec::new()) };
        assert!(theme.template_for(&video).is_some_and(|template| template.free_form), "Blank, with its media");
        let shown = song_slide(&video, &theme);
        let on_layer = theme.template_for(&shown).expect("a layout");
        assert!(!on_layer.free_form, "drawn with {}", on_layer.name);
        assert_eq!(Some(on_layer.id), theme.template_for(&Slide::new(Vec::new())).map(|template| template.id));
        assert_eq!(Slide { template: None, ..shown }, video, "nothing else of it changes");
        let words = Slide::new(vec![sp_model::Object::text(sp_model::Role::primary(), "Welcome")]);
        assert_eq!(song_slide(&words, &theme), words);
    }

    #[test]
    fn a_slide_of_one_file_filling_the_screen_is_known_as_that_and_no_other_slide_is() {
        for fit in [sp_model::ImageFit::Fill, sp_model::ImageFit::Fit] {
            let slide = media_slide("/media/welcome.mp4", "Welcome", fit);
            assert_eq!(whole_media(&slide, "/media/welcome.mp4"), Some(fit));
            // Another file's video, a box that is not the whole slide, a second object.
            assert_eq!(whole_media(&slide, "/media/other.mp4"), None);
            let mut smaller = slide.clone();
            smaller.objects[0].frame = None;
            assert_eq!(whole_media(&smaller, "/media/welcome.mp4"), None);
            let mut two = slide.clone();
            two.objects.push(two.objects[0].clone());
            assert_eq!(whole_media(&two, "/media/welcome.mp4"), None);
        }
    }

    #[test]
    fn a_picture_or_video_on_the_layer_is_one_box_filling_the_screen_as_its_item_is_set() {
        let slide = media_slide("/media/notices.mp4", "notices.mp4", sp_model::ImageFit::Fit);
        assert_eq!(slide.objects.len(), 1);
        let object = &slide.objects[0];
        assert_eq!(object.frame, Some(sp_model::WHOLE_SLIDE));
        assert!(matches!(
            &object.kind,
            sp_model::ObjectKind::Image { file, fit: sp_model::ImageFit::Fit, .. } if file == "/media/notices.mp4"
        ));
        assert!(object.fill.is_none() && object.stroke.is_none(), "nothing drawn around it");
        assert_eq!(media_theme().background, Some(sp_model::Rgba::BLACK), "black covers what is under the layer");
    }

    #[test]
    fn a_video_on_the_layer_whose_scaling_is_chosen_later_keeps_its_slide_but_for_that() {
        use sp_model::ImageFit::{Fill, Fit};
        let filling = media_slide("/media/notices.mp4", "notices.mp4", Fill);
        assert_eq!(refitted(&filling, Fill), None, "nothing to tell the screens");
        let whole = refitted(&filling, Fit).expect("another scaling");
        assert!(matches!(&whole.objects[0].kind, sp_model::ObjectKind::Image { fit: Fit, .. }));
        assert_eq!(refitted(&whole, Fill), Some(filling), "nothing else of it changed");
    }

    /// A song asked to play on the layer from one of its slides starts there, goes on to the next
    /// and round to the first; from one that is disabled, or gone, it is refused.
    #[test]
    fn a_song_starts_on_the_layer_from_the_slide_asked_for() {
        let mut song = sp_model::parse_song_text("Notices", "One\n\nTwo\n\nThree\n");
        let ids: Vec<Uuid> = song.slides().map(|(_, slide)| slide.id).collect();
        assert_eq!(ids.len(), 3);
        assert_eq!(slide_to_start(&song, ids[1]), Ok(1));
        song.groups[0].slides[1].enabled = false;
        let refused = slide_to_start(&song, ids[1]).expect_err("disabled");
        assert_ne!(slide_to_start(&song, Uuid::new_v4()).expect_err("gone"), refused);
        assert_eq!(slide_to_start(&song, ids[2]), Ok(2), "the others keep their places");
        song.groups[0].slides[1].enabled = true;
        song.groups[0].slides[0].enabled = false;
        let mut round = vec![slide_to_start(&song, ids[1]).expect("on")];
        for _ in 0..3 {
            round.extend(next_slide_round(&song, round.last().copied()));
        }
        assert_eq!(round, [1, 2, 1, 2], "round, past the one that is off");
        song.groups[0].slides[0].enabled = true;
        assert_eq!(next_slide_round(&song, Some(2)), Some(0), "to the first after the last");
    }

    /// A media playlist whose clicks are set to the Announcements layer: a click on it, or in the
    /// strip on a picture of it while it is shown there, plays it there from that picture, the
    /// first time too. The same picture in All Media, or by itself in a playlist, goes behind the
    /// words as before, and so does a video input. Switched off, it all goes behind the words
    /// again, though it has played there.
    #[test]
    fn the_clicks_of_a_media_playlist_go_where_it_says() {
        let picture = sp_model::MediaItem::new("Welcome.png".to_owned(), "/pictures/Welcome.png".into());
        let settings = sp_model::NdiMedia { source: Some("PC (Camera)".to_owned()), muted: false };
        let mut camera = sp_model::MediaItem::ndi(Uuid::new_v4(), "Camera".to_owned(), settings);
        camera.path = "/pictures/Camera".into();
        let mut list = crate::media::Playlist::new("Before church".to_owned());
        list.files = vec![picture.path.clone(), camera.path.clone()];
        let what = Announce::MediaPlaylist(list.id);
        let id = list.id;
        let mut state = crate::home::HomeState {
            media_playlist_shown: Some(id),
            media_playlists: vec![list],
            ..crate::home::HomeState::default()
        };
        assert_eq!((in_the_strip(&state, &picture), for_media_playlist(&state, id)), (None, None), "as before");
        state.media_playlists[0].announce = true;
        assert_eq!(in_the_strip(&state, &picture), Some((what, Some(picture.id))));
        assert_eq!(for_media_playlist(&state, id), Some((what, None)));
        assert_eq!(in_the_strip(&state, &camera), None, "a video input can't play there");
        assert_eq!(for_media(&state, &picture), None, "by itself in a playlist");
        state.media_playlist_shown = None;
        assert_eq!(in_the_strip(&state, &picture), None, "in All Media");
        // Off again, after it has played there; and while it still does.
        state.media_playlist_shown = Some(id);
        state.media_playlists[0].announce = false;
        state.announced_last = Some(what);
        state.announcement_live = Some((what, "Before church".to_owned()));
        clicks_let_go(&mut state, id);
        assert_eq!(in_the_strip(&state, &picture), Some((what, Some(picture.id))), "it plays there now");
        // Once it has left the layer, however it did, it is forgotten without being switched again.
        state.announcement_live = None;
        assert_eq!(last_announced(&state), None);
        assert_eq!((in_the_strip(&state, &picture), for_media_playlist(&state, id)), (None, None));
    }

    /// `media-playlist stop` ends what `media-playlist play` put on the layer: a playlist set to
    /// always play there, also one let go of while it plays; nothing else announced.
    #[test]
    fn stop_ends_a_media_playlist_only_where_its_tick_put_it() {
        let list = crate::media::Playlist::new("Loop".to_owned());
        let id = list.id;
        let mut state = crate::home::HomeState { media_playlists: vec![list], ..crate::home::HomeState::default() };
        state.media_playlists[0].announce = true;
        assert!(!stops_as_a_playlist(&state), "nothing plays there");
        let on = |state: &mut crate::home::HomeState, what| {
            state.announced_last = Some(what);
            state.announcement_live = Some((what, "Loop".to_owned()));
        };
        on(&mut state, Announce::Song(0));
        assert!(!stops_as_a_playlist(&state), "a song");
        on(&mut state, Announce::MediaPlaylist(id));
        assert!(stops_as_a_playlist(&state));
        state.media_playlists[0].announce = false;
        assert!(!stops_as_a_playlist(&state), "announced by hand or by a macro");
        clicks_let_go(&mut state, id);
        assert!(stops_as_a_playlist(&state), "it went there by the tick");
        assert_eq!(playlist_up(&state), Some(("Loop", true)));
    }

    /// Started again, a media playlist goes to the layer while its tick is on, and once it is off
    /// for as long as it plays there still: never behind the words too.
    #[test]
    fn a_playlist_let_go_of_starts_on_the_layer_until_it_has_left_it() {
        let list = crate::media::Playlist::new("Loop".to_owned());
        let id = list.id;
        let what = Announce::MediaPlaylist(id);
        let mut state = crate::home::HomeState { media_playlists: vec![list], ..crate::home::HomeState::default() };
        assert!(!starts_announced(&state, id));
        (state.announced_last, state.announcement_live) = (Some(what), Some((what, "Loop".to_owned())));
        assert!(!starts_announced(&state, id), "announced by hand: its own Play is for behind the words");
        assert_eq!(playlist_up(&state), Some(("Loop", false)));
        state.media_playlists[0].announce = true;
        assert!(starts_announced(&state, id));
        state.media_playlists[0].announce = false;
        clicks_let_go(&mut state, id);
        assert!(starts_announced(&state, id), "it plays there still");
        assert!(!starts_announced(&state, Uuid::new_v4()), "another");
        // A slide took it off all but a lobby screen: started or clicked, it doesn't go over the slide.
        assert_eq!(for_media_playlist(&state, id), Some((what, None)));
        state.announced_in_lobby_only = true;
        assert_eq!((starts_announced(&state, id), for_media_playlist(&state, id)), (false, None));
        assert!(stops_as_a_playlist(&state), "Stop still ends it there");
        state.media_playlists[0].announce = true;
        assert!(starts_announced(&state, id), "with the tick it goes there all the same");
        state.media_playlists[0].announce = false;
        state.announced_in_lobby_only = false;
        state.announcement_live = None;
        assert!(!starts_announced(&state, id));
        assert_eq!(playlist_up(&state), None);
    }

    #[test]
    fn a_picture_or_video_chosen_for_the_announcements_plays_there_when_clicked_every_time() {
        use sp_model::{Announced, MediaItem, ShowAction};
        let canva = Path::new("/library/Media/Canva Sync");
        let video = MediaItem::new("Notices.mp4".to_owned(), "/library/Media/Canva Sync/Notices.mp4".into());
        let picture = MediaItem::new("Welcome.png".to_owned(), "/pictures/Welcome.png".into());
        let mut loop_list = crate::media::Playlist::new("Loop".to_owned());
        loop_list.files = vec![video.path.clone(), picture.path.clone()];
        let mut synced = crate::media::Playlist::new("Announcements".to_owned());
        synced.folder = Some(canva.to_owned());
        synced.files = vec![video.path.clone()];
        let other = crate::media::Playlist::new("Backgrounds".to_owned());
        let playlists = vec![loop_list.clone(), synced.clone(), other.clone()];
        let step = |what| crate::macros::Macro {
            actions: vec![ShowAction::Announce { what }],
            ..crate::macros::Macro::new("Before the service".to_owned())
        };
        let nowhere = Path::new("/elsewhere");
        let plain = vec![loop_list.clone(), other.clone()];

        // Nothing chosen for the layer: a click shows it behind the words, as before.
        assert_eq!(of_media(&video, None, &[], &plain, nowhere), None);
        assert_eq!(of_playlist(loop_list.id, None, &[], &plain, nowhere), None);
        // Played there (now, or before and cleared since, or taken off by a slide): there again.
        assert_eq!(
            of_media(&video, Some(Announce::Media(video.id)), &[], &plain, nowhere),
            Some((Announce::Media(video.id), Some(video.id)))
        );
        assert_eq!(of_media(&picture, Some(Announce::Media(video.id)), &[], &plain, nowhere), None, "only that one");
        // A media playlist played there: any of its items plays it, from that item.
        let last = Some(Announce::MediaPlaylist(loop_list.id));
        assert_eq!(
            of_media(&picture, last, &[], &plain, nowhere),
            Some((Announce::MediaPlaylist(loop_list.id), Some(picture.id)))
        );
        assert_eq!(
            of_playlist(loop_list.id, last, &[], &plain, nowhere),
            Some((Announce::MediaPlaylist(loop_list.id), None))
        );
        assert_eq!(of_playlist(other.id, last, &[], &plain, nowhere), None);
        // A macro's step plays it there (a start-up macro's loop): the first click too.
        let macros = [step(Announced::MediaPlaylist { id: loop_list.id })];
        assert_eq!(
            of_media(&picture, None, &macros, &plain, nowhere),
            Some((Announce::MediaPlaylist(loop_list.id), Some(picture.id)))
        );
        let macros = [step(Announced::Media { id: picture.id })];
        assert_eq!(
            of_media(&picture, None, &macros, &plain, nowhere),
            Some((Announce::Media(picture.id), Some(picture.id)))
        );
        assert_eq!(of_media(&video, None, &macros, &plain, nowhere), None);
        // The media playlist following Canva Sync's folder is the church's announcements.
        assert_eq!(
            of_media(&video, None, &[], &playlists, canva),
            Some((Announce::MediaPlaylist(synced.id), Some(video.id)))
        );
        assert_eq!(
            of_playlist(synced.id, None, &[], &playlists, canva),
            Some((Announce::MediaPlaylist(synced.id), None))
        );
        assert_eq!(of_media(&picture, None, &[], &playlists, canva), None, "not in it");
        // What last played there comes first: the video plays on in the loop it was playing in.
        let last = Some(Announce::MediaPlaylist(loop_list.id));
        assert_eq!(
            of_media(&video, last, &[], &playlists, canva),
            Some((Announce::MediaPlaylist(loop_list.id), Some(video.id)))
        );
    }

    #[test]
    fn a_click_on_what_the_layer_shows_already_changes_nothing() {
        let (a, b, list) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let video = Announce::Media(a);
        assert!(shows_already(Some((video, Some(a), true)), video, Some(a)), "the video isn't started again");
        assert!(
            !shows_already(Some((video, Some(a), false)), video, Some(a)),
            "back over the slides after a slide took it off"
        );
        assert!(!shows_already(None, video, Some(a)));
        let round = Announce::MediaPlaylist(list);
        assert!(shows_already(Some((round, Some(a), true)), round, Some(a)));
        assert!(!shows_already(Some((round, Some(a), true)), round, Some(b)), "another of its items: on to it");
        assert!(shows_already(Some((round, Some(a), true)), round, None), "the playlist itself, playing");
        assert!(!shows_already(Some((video, Some(a), true)), round, Some(a)), "the same video, from a playlist");
    }

    #[test]
    fn only_a_screen_in_use_showing_announcements_and_no_slides_keeps_them_when_a_slide_goes_up() {
        use crate::screens::{Kind, Look, Output, Screen};
        let screen = |look: Look, output: Output, kind: Kind| Screen {
            look,
            output,
            kind,
            ..Screen::new("S".to_owned(), Output::Window)
        };
        let usual = screen(Look::default(), Output::Window, Kind::Audience);
        let lobby_look = Look { slides: false, ..Look::default() };
        assert!(!lobby_screen(std::slice::from_ref(&usual)), "screens that show slides take them off");
        assert!(
            lobby_screen(&[usual.clone(), screen(lobby_look, Output::Window, Kind::Audience)]),
            "a lobby keeps them"
        );
        assert!(!lobby_screen(&[screen(lobby_look, Output::Off, Kind::Audience)]), "one switched off doesn't count");
        assert!(!lobby_screen(&[screen(lobby_look, Output::Window, Kind::Stage)]), "nor a stage screen");
        let no_announcements = Look { slides: false, announcements: false, ..Look::default() };
        assert!(!lobby_screen(&[screen(no_announcements, Output::Window, Kind::Audience)]), "nor one without them");
    }
}
